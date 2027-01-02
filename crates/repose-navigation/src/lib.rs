#![allow(non_snake_case)]
pub mod deeplink;
pub mod scene;

pub use scene::{
    DialogSceneStrategy, ListDetailSceneStrategy, NavDisplayWithStrategy, NavEntryInfo, PaneMode,
    Scene, SceneRole, SceneStrategy, SinglePaneSceneStrategy,
};

use std::{
    any::{Any, TypeId},
    cell::{Cell, RefCell},
    fmt::Debug,
    rc::Rc,
};

use repose_core::*;
use serde::{Deserialize, Serialize};

pub trait NavKey: Clone + Debug + 'static + Serialize + for<'de> Deserialize<'de> {}
impl<T> NavKey for T where T: Clone + Debug + 'static + Serialize + for<'de> Deserialize<'de> {}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TransitionDir {
    None,
    Push,
    Pop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavedStateTypeError {
    key: &'static str,
    expected: TypeId,
    actual: TypeId,
}

impl SavedStateTypeError {
    pub fn key(&self) -> &'static str {
        self.key
    }

    pub fn expected(&self) -> TypeId {
        self.expected
    }

    pub fn actual(&self) -> TypeId {
        self.actual
    }
}

impl std::fmt::Display for SavedStateTypeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "saved result {:?} has the wrong type", self.key)
    }
}

impl std::error::Error for SavedStateTypeError {}

pub struct SavedState {
    map: RefCell<std::collections::HashMap<&'static str, Box<dyn Any>>>,
    results: RefCell<std::collections::HashMap<&'static str, Box<dyn Any>>>,
    active: Cell<bool>,
    current: Cell<bool>,
}

impl Default for SavedState {
    fn default() -> Self {
        Self {
            map: RefCell::new(std::collections::HashMap::new()),
            results: RefCell::new(std::collections::HashMap::new()),
            active: Cell::new(true),
            current: Cell::new(true),
        }
    }
}

impl SavedState {
    pub fn remember<T: 'static + Clone>(
        &self,
        key: &'static str,
        init: impl FnOnce() -> T,
    ) -> Rc<RefCell<T>> {
        if !self.active.get() {
            return Rc::new(RefCell::new(init()));
        }
        if let Some(b) = self.map.borrow().get(key)
            && let Some(rc) = b.downcast_ref::<Rc<RefCell<T>>>()
        {
            // A covered entry still composed (a list pane, the screen under a
            // dialog, a predictive-back preview) keeps what it saved.
            return rc.clone();
        }
        if !self.current.get() {
            // But it may not create new slots that would outlive it.
            return Rc::new(RefCell::new(init()));
        }
        let rc = Rc::new(RefCell::new(init()));
        self.map.borrow_mut().insert(key, Box::new(rc.clone()));
        rc
    }

    fn deactivate(&self) {
        self.active.set(false);
        self.current.set(false);
    }

    fn set_current(&self, current: bool) {
        if self.active.get() {
            self.current.set(current);
        }
    }

    fn is_active(&self) -> bool {
        self.active.get()
    }

    fn set_result_unchecked<T: 'static>(&self, key: &'static str, val: T) {
        self.results.borrow_mut().insert(key, Box::new(val));
    }

    /// Stores a one-shot, in-memory result. A later set for the same slot
    /// replaces the previous value.
    pub fn set_result<T: 'static>(&self, key: &'static str, val: T) {
        if self.active.get() && self.current.get() {
            self.set_result_unchecked(key, val);
        }
    }

    pub fn try_set_result<T: 'static>(&self, key: &'static str, val: T) -> bool {
        if !self.active.get() || !self.current.get() {
            return false;
        }
        self.set_result_unchecked(key, val);
        true
    }

    /// Takes a result only when its type matches. A mismatch reports both
    /// type IDs and leaves the stored value available for the correct type.
    pub fn try_take_result<T: 'static>(
        &self,
        key: &'static str,
    ) -> Result<Option<T>, SavedStateTypeError> {
        if !self.active.get() || !self.current.get() {
            return Ok(None);
        }
        let mut results = self.results.borrow_mut();
        let Some(value) = results.remove(key) else {
            return Ok(None);
        };
        let actual = (*value).type_id();
        match value.downcast::<T>() {
            Ok(value) => Ok(Some(*value)),
            Err(value) => {
                results.insert(key, value);
                Err(SavedStateTypeError {
                    key,
                    expected: TypeId::of::<T>(),
                    actual,
                })
            }
        }
    }

    pub fn take_result<T: 'static>(&self, key: &'static str) -> Option<T> {
        self.try_take_result(key).ok().flatten()
    }
}

struct Entry<K: NavKey> {
    id: u64,
    key: K,
    saved: Rc<SavedState>,
    /// Scope owned by this navigation entry.
    /// Disposed when the entry is popped, so `scoped_effect` cleanups run on unmount.
    scope: Scope,
}

struct BackState<K: NavKey> {
    entries: Vec<Entry<K>>,
    next_id: u64,
    last_dir: TransitionDir,
    transition_id: u64,
    /// Set when the pop came from a predictive-back gesture that already
    /// played the transition.
    gesture_pop: bool,
}

#[derive(Clone)]
pub struct NavBackStack<K: NavKey> {
    inner: Rc<RefCell<BackState<K>>>,
    version: Rc<Signal<u64>>,
    pub(crate) stack_id: u64,
}
impl<K: NavKey> NavBackStack<K> {
    pub fn top(&self) -> Option<(u64, K, Rc<SavedState>, Scope)> {
        let s = self.inner.borrow();
        s.entries
            .last()
            .map(|e| (e.id, e.key.clone(), e.saved.clone(), e.scope.clone()))
    }
    pub fn current(&self) -> Option<(u64, K, Rc<SavedState>, Scope)> {
        self.top()
    }
    pub fn current_id(&self) -> Option<u64> {
        self.inner.borrow().entries.last().map(|entry| entry.id)
    }
    pub fn is_current(&self, entry_id: u64) -> bool {
        self.current_id() == Some(entry_id)
    }
    pub fn transition_id(&self) -> u64 {
        self.inner.borrow().transition_id
    }
    /// Every entry, root first.
    pub fn snapshot(&self) -> Vec<(u64, K, Rc<SavedState>, Scope)> {
        self.inner
            .borrow()
            .entries
            .iter()
            .map(|entry| {
                (
                    entry.id,
                    entry.key.clone(),
                    entry.saved.clone(),
                    entry.scope.clone(),
                )
            })
            .collect()
    }
    pub fn entry(&self, entry_id: u64) -> Option<(K, Rc<SavedState>, Scope)> {
        self.inner
            .borrow()
            .entries
            .iter()
            .find(|entry| entry.id == entry_id)
            .map(|entry| (entry.key.clone(), entry.saved.clone(), entry.scope.clone()))
    }
    pub fn size(&self) -> usize {
        self.inner.borrow().entries.len()
    }
    pub fn last_dir(&self) -> TransitionDir {
        self.inner.borrow().last_dir
    }
    pub fn gesture_pop(&self) -> bool {
        self.inner.borrow().gesture_pop
    }
    fn bump(&self) {
        let v = self.version.get();
        self.version.set(v.wrapping_add(1));
    }

    fn fresh_entry(&self, s: &mut BackState<K>, key: K) {
        let id = s.next_id;
        s.next_id += 1;
        if let Some(previous) = s.entries.last() {
            previous.saved.set_current(false);
        }
        s.entries.push(Entry {
            id,
            key,
            saved: Rc::new(SavedState::default()),
            scope: Scope::new(),
        });
    }

    fn push_inner(&self, key: K) {
        let mut s = self.inner.borrow_mut();
        self.fresh_entry(&mut s, key);
        s.last_dir = TransitionDir::Push;
        s.gesture_pop = false;
        s.transition_id = s.transition_id.wrapping_add(1);
    }

    fn pop_entries(&self, count: usize) -> bool {
        if count == 0 {
            return false;
        }
        let entries = {
            let mut s = self.inner.borrow_mut();
            let count = count.min(s.entries.len().saturating_sub(1));
            if count == 0 {
                return false;
            }
            let split_at = s.entries.len() - count;
            let entries = s.entries.split_off(split_at);
            if let Some(entry) = s.entries.last() {
                entry.saved.set_current(true);
            }
            s.last_dir = TransitionDir::Pop;
            s.gesture_pop = repose_core::back::take_committed();
            s.transition_id = s.transition_id.wrapping_add(1);
            entries
        };
        self.bump();
        for entry in entries {
            entry.saved.deactivate();
            entry.scope.dispose();
        }
        true
    }

    fn pop_inner(&self) -> bool {
        self.pop_entries(1)
    }

    fn pop_with_result_for_entry<T: 'static>(
        &self,
        entry_id: u64,
        slot: &'static str,
        value: T,
    ) -> bool {
        let parent_saved = {
            let s = self.inner.borrow();
            if s.entries.len() <= 1 || s.entries.last().map(|entry| entry.id) != Some(entry_id) {
                return false;
            }
            s.entries[s.entries.len() - 2].saved.clone()
        };
        parent_saved.set_result_unchecked(slot, value);
        self.pop_inner()
    }

    pub fn pop_with_result<T: 'static>(&self, slot: &'static str, value: T) -> bool {
        let entry_id = self.inner.borrow().entries.last().map(|entry| entry.id);
        entry_id.is_some_and(|entry_id| self.pop_with_result_for_entry(entry_id, slot, value))
    }

    pub fn set_result_for<T: 'static, F: Fn(&K) -> bool>(
        &self,
        predicate: F,
        slot: &'static str,
        value: T,
    ) -> bool {
        let s = self.inner.borrow();
        let Some(entry) = s.entries.iter().rev().find(|entry| predicate(&entry.key)) else {
            return false;
        };
        if !entry.saved.is_active() {
            return false;
        }
        entry.saved.set_result_unchecked(slot, value);
        drop(s);
        self.bump();
        true
    }

    /// Replace the top entry with a fresh destination.
    /// The replacement always gets a fresh `SavedState`: carrying the popped
    /// entry's state across would leak scroll/`remember_saveable` values
    /// between unrelated destinations.
    fn replace_inner(&self, key: K) {
        let old = {
            let mut s = self.inner.borrow_mut();
            let old = s.entries.pop();
            self.fresh_entry(&mut s, key);
            s.last_dir = TransitionDir::Push;
            s.gesture_pop = false;
            s.transition_id = s.transition_id.wrapping_add(1);
            old
        };
        self.bump();
        if let Some(e) = old {
            e.saved.deactivate();
            e.scope.dispose();
        }
    }

    /// Serializes route keys only. `remember_saveable` values and one-shot
    /// results remain in memory and are intentionally not serialized.
    pub fn to_json(&self) -> String
    where
        K: Serialize,
    {
        let s = self.inner.borrow();
        let keys: Vec<&K> = s.entries.iter().map(|e| &e.key).collect();
        serde_json::to_string(&keys).unwrap_or_else(|e| {
            log::error!("NavBackStack::to_json serialization failed: {e}; keeping stack");
            serde_json::to_string(&keys).unwrap_or("[]".into())
        })
    }

    /// Restore from `to_json` output. Rejects empty/malformed payloads and
    /// always keeps at least one entry, so a failed restore can never leave
    /// the navigator rendering an empty screen with a dead back handler.
    pub fn from_json(&self, json: &str)
    where
        K: for<'de> Deserialize<'de>,
    {
        let Ok(keys) = serde_json::from_str::<Vec<K>>(json) else {
            log::error!("NavBackStack::from_json: malformed payload; keeping current stack");
            return;
        };
        if keys.is_empty() {
            log::error!("NavBackStack::from_json: empty stack rejected; keeping current stack");
            return;
        }
        let old_entries = {
            let mut s = self.inner.borrow_mut();
            let old = std::mem::take(&mut s.entries);
            for k in keys {
                self.fresh_entry(&mut s, k);
            }
            s.last_dir = TransitionDir::None;
            s.gesture_pop = false;
            s.transition_id = s.transition_id.wrapping_add(1);
            old
        };
        self.bump();
        for e in old_entries {
            e.saved.deactivate();
            e.scope.dispose();
        }
    }
}

#[derive(Clone)]
pub struct Navigator<K: NavKey> {
    pub stack: NavBackStack<K>,
}
impl<K: NavKey> Navigator<K> {
    pub fn push(&self, k: K) {
        self.stack.push_inner(k);
        self.stack.bump();
    }
    pub fn replace(&self, k: K) {
        self.stack.replace_inner(k);
    }
    pub fn pop(&self) -> bool {
        if self.stack.size() <= 1 {
            return false;
        }
        self.stack.pop_inner()
    }
    pub fn pop_with_result<T: 'static>(&self, slot: &'static str, value: T) -> bool {
        self.stack.pop_with_result(slot, value)
    }
    pub fn set_result_for<T: 'static, F: Fn(&K) -> bool>(
        &self,
        predicate: F,
        slot: &'static str,
        value: T,
    ) -> bool {
        self.stack.set_result_for(predicate, slot, value)
    }
    pub fn clear_and_push(&self, k: K) {
        let old_entries = {
            let mut s = self.stack.inner.borrow_mut();
            let old = std::mem::take(&mut s.entries);
            self.stack.fresh_entry(&mut s, k);
            s.last_dir = TransitionDir::Push;
            s.gesture_pop = false;
            s.transition_id = s.transition_id.wrapping_add(1);
            old
        };
        self.stack.bump();
        for e in old_entries {
            e.saved.deactivate();
            e.scope.dispose();
        }
    }
    pub fn pop_to<F: Fn(&K) -> bool>(&self, pred: F, inclusive: bool) {
        let count = {
            let s = self.stack.inner.borrow();
            if s.entries.is_empty() {
                0
            } else if let Some(idx) = s.entries.iter().rposition(|e| pred(&e.key)) {
                let raw = s.entries.len() - idx - (if inclusive { 0 } else { 1 });
                raw.min(s.entries.len().saturating_sub(1))
            } else {
                0
            }
        };
        self.stack.pop_entries(count);
    }
}

#[track_caller]
pub fn remember_back_stack<K: NavKey>(start: K) -> std::rc::Rc<NavBackStack<K>> {
    let caller = std::panic::Location::caller();
    remember_back_stack_with_key(
        format!(
            "nav3:stack:{}:{}:{}",
            file!(),
            caller.line(),
            caller.column()
        ),
        start,
    )
}

/// Explicit-key variant for dynamic hosts (loops, tab hosts) where several
/// stacks share one call site. Keys must be unique per stack.
pub fn remember_back_stack_with_key<K: NavKey>(
    key: impl Into<String>,
    start: K,
) -> std::rc::Rc<NavBackStack<K>> {
    let key = key.into();
    remember_with_key(key, || NavBackStack {
        inner: std::rc::Rc::new(std::cell::RefCell::new(BackState {
            entries: vec![Entry {
                id: 1,
                key: start,
                saved: std::rc::Rc::new(SavedState::default()),
                scope: Scope::new(),
            }],
            next_id: 2,
            last_dir: TransitionDir::None,
            transition_id: 0,
            gesture_pop: false,
        })),
        version: std::rc::Rc::new(signal(0)),
        stack_id: unique_component_id(),
    })
}

pub struct EntryScope<K: NavKey> {
    id: u64,
    key: K,
    saved: Rc<SavedState>,
    scope: Scope,
    nav: Navigator<K>,
}
impl<K: NavKey> EntryScope<K> {
    pub fn new(id: u64, key: K, saved: Rc<SavedState>, scope: Scope, nav: Navigator<K>) -> Self {
        Self {
            id,
            key,
            saved,
            scope,
            nav,
        }
    }
    pub fn id(&self) -> u64 {
        self.id
    }
    pub fn key(&self) -> &K {
        &self.key
    }
    pub fn is_current(&self) -> bool {
        self.nav.stack.is_current(self.id)
    }
    pub fn navigator(&self) -> Navigator<K> {
        self.nav.clone()
    }
    pub fn run<R>(&self, f: impl FnOnce() -> R) -> R {
        self.scope.run(f)
    }
    pub fn remember_saveable<T: 'static + Clone>(
        &self,
        slot: &'static str,
        init: impl FnOnce() -> T,
    ) -> Rc<RefCell<T>> {
        self.saved.remember(slot, init)
    }
    pub fn set_result<T: 'static>(&self, slot: &'static str, v: T) -> bool {
        if !self.saved.try_set_result(slot, v) {
            return false;
        }
        self.nav.stack.bump();
        true
    }
    pub fn try_take_result<T: 'static>(
        &self,
        slot: &'static str,
    ) -> Result<Option<T>, SavedStateTypeError> {
        if !self.is_current() {
            return Ok(None);
        }
        let result = self.saved.try_take_result(slot);
        if matches!(&result, Ok(Some(_))) {
            self.nav.stack.bump();
        }
        result
    }
    pub fn take_result<T: 'static>(&self, slot: &'static str) -> Option<T> {
        self.try_take_result(slot).ok().flatten()
    }
    pub fn pop_with_result<T: 'static>(&self, slot: &'static str, value: T) -> bool {
        self.nav
            .stack
            .pop_with_result_for_entry(self.id, slot, value)
    }
    pub fn set_result_for<T: 'static, F: Fn(&K) -> bool>(
        &self,
        predicate: F,
        slot: &'static str,
        value: T,
    ) -> bool {
        self.is_current() && self.nav.set_result_for(predicate, slot, value)
    }
}

pub type EntryRenderer<K> = Rc<dyn Fn(&EntryScope<K>) -> View>;
pub fn renderer<K: NavKey>(f: impl Fn(&EntryScope<K>) -> View + 'static) -> EntryRenderer<K> {
    Rc::new(f)
}

#[derive(Clone, Copy)]
pub struct NavTransition {
    pub slide_px: f32,
    pub fade: bool,
    pub spec: AnimationSpec,
}
impl Default for NavTransition {
    fn default() -> Self {
        Self {
            slide_px: 60.0,
            fade: true,
            spec: AnimationSpec::fast(),
        }
    }
}
pub fn NavDisplay<K: NavKey>(
    stack: Rc<NavBackStack<K>>,
    make_view: EntryRenderer<K>,
    on_back: Option<Rc<dyn Fn()>>,
    transition: NavTransition,
) -> View {
    NavDisplayWithStrategy(
        stack,
        Rc::new(SinglePaneSceneStrategy),
        make_view,
        on_back,
        transition,
    )
}

/// Back-dispatcher
///
/// A platform runner calls [`back::handle`] on a back press and
/// [`back::can_handle`] to decide whether the system should receive the press
/// instead. The app sets the handler during composition.
pub mod back {
    use std::{cell::RefCell, rc::Rc};

    type Handler = Rc<dyn Fn() -> bool>;
    type Check = Rc<dyn Fn() -> bool>;

    struct Installed {
        handler: Handler,
        check: Option<Check>,
        owner: String,
    }

    #[derive(Default)]
    struct Registry {
        base: Option<Handler>,
        base_check: Option<Check>,
        current: Option<Handler>,
        current_check: Option<Check>,
        installed: Vec<Installed>,
    }

    thread_local! {
        static REGISTRY: RefCell<Registry> = RefCell::new(Registry::default());
    }

    /// Set the base handler. Without a check it is assumed to handle back.
    pub fn set(handler: Option<Handler>) {
        set_checked(handler, None);
    }

    /// Set the base handler and, when known, whether it would consume a press.
    ///
    /// A root screen can keep a handler installed for popping while reporting
    /// `can_handle = false`, so Android plays its own back-to-home animation
    /// instead of a dead gesture.
    pub fn set_checked(handler: Option<Handler>, check: Option<Check>) {
        let _ = REGISTRY.try_with(|registry| {
            let mut registry = registry.borrow_mut();
            registry.base = handler;
            registry.base_check = check;
            sync_current(&mut registry);
        });
    }

    pub(crate) fn current() -> Option<Handler> {
        REGISTRY
            .try_with(|registry| registry.borrow().current.clone())
            .unwrap_or(None)
    }

    fn same_handler(a: &Handler, b: &Handler) -> bool {
        Rc::ptr_eq(a, b)
    }

    fn sync_current(registry: &mut Registry) {
        if let Some(entry) = registry.installed.last() {
            registry.current = Some(entry.handler.clone());
            registry.current_check = entry.check.clone();
        } else {
            registry.current = registry.base.clone();
            registry.current_check = registry.base_check.clone();
        }
    }

    pub(crate) fn install(
        handler: Handler,
        check: Option<Check>,
        owner: String,
    ) -> Option<Handler> {
        REGISTRY
            .try_with(|slot| {
                let mut registry = slot.borrow_mut();
                let previous = registry.current.clone();
                registry.installed.retain(|entry| entry.owner != owner);
                registry.installed.push(Installed {
                    handler: handler.clone(),
                    check,
                    owner,
                });
                sync_current(&mut registry);
                previous
            })
            .ok()
            .flatten()
    }

    pub(crate) fn restore(handler: &Handler) {
        let _ = REGISTRY.try_with(|slot| {
            let mut registry = slot.borrow_mut();
            let Some(index) = registry
                .installed
                .iter()
                .position(|entry| same_handler(&entry.handler, handler))
            else {
                return;
            };
            registry.installed.remove(index);
            sync_current(&mut registry);
        });
    }

    /// Whether the active handler says it would consume a press.
    pub fn can_handle() -> bool {
        REGISTRY
            .try_with(|registry| {
                let registry = registry.borrow();
                if registry.current.is_none() {
                    return false;
                }
                registry.current_check.as_ref().is_none_or(|check| check())
            })
            .unwrap_or(false)
    }

    pub fn handle() -> bool {
        let handler = current();
        handler.is_some_and(|handler| handler())
    }

    #[cfg(test)]
    pub(crate) fn reset_for_test() {
        let _ = REGISTRY.try_with(|registry| *registry.borrow_mut() = Registry::default());
    }
}

/// Install/uninstall the global back handler for the displayed stack entry.
#[track_caller]
pub fn InstallBackHandler<K: NavKey>(stack: NavBackStack<K>) -> Dispose {
    let nav = Navigator {
        stack: stack.clone(),
    };
    let handler: Rc<dyn Fn() -> bool> = Rc::new(move || nav.pop());
    let check: Rc<dyn Fn() -> bool> = {
        let stack = stack.clone();
        Rc::new(move || stack.size() > 1)
    };
    let handler_for_effect = handler.clone();
    let check_for_effect = check.clone();
    let owner = format!("navigation-back:{}", stack.stack_id);
    let key = format!(
        "navigation-back-effect:{}:{}:{}:{}",
        file!(),
        line!(),
        column!(),
        owner
    );
    let install = move || {
        back::install(
            handler_for_effect.clone(),
            Some(check_for_effect.clone()),
            owner.clone(),
        );
        on_unmount(move || back::restore(&handler_for_effect))
    };
    if current_scope().is_some() {
        effect_once_with_key(key, install)
    } else {
        install()
    }
}

#[cfg(test)]
mod nav_state_tests {
    use super::*;

    #[test]
    fn from_json_rejects_empty_and_malformed() {
        repose_core::runtime::ComposeGuard::begin();
        let stack = remember_back_stack("home".to_string());
        let _hold = repose_core::runtime::ComposeGuard::begin();
        let nav = Navigator {
            stack: (*stack).clone(),
        };
        nav.push("details".to_string());
        assert_eq!(nav.stack.size(), 2);

        nav.stack.from_json("[]");
        assert_eq!(nav.stack.size(), 2, "empty restore must keep the stack");

        nav.stack.from_json("not json");
        assert_eq!(nav.stack.size(), 2, "malformed restore must keep the stack");

        nav.stack.from_json("[\"only\"]");
        assert_eq!(nav.stack.size(), 1);
    }

    #[test]
    fn pop_with_result_reaches_parent() {
        repose_core::runtime::ComposeGuard::begin();
        let stack = remember_back_stack("home".to_string());
        let _hold = repose_core::runtime::ComposeGuard::begin();
        let nav = Navigator {
            stack: (*stack).clone(),
        };
        nav.push("child".to_string());
        assert!(nav.pop_with_result("result", 42u32));
        let (_, _, saved, _) = nav.stack.top().expect("parent");
        assert!(saved.try_take_result::<String>("result").is_err());
        assert_eq!(saved.take_result::<u32>("result"), Some(42));
    }

    #[test]
    fn stale_saved_state_handles_do_not_write_after_push() {
        repose_core::runtime::ComposeGuard::begin();
        let stack = remember_back_stack("home".to_string());
        let _hold = repose_core::runtime::ComposeGuard::begin();
        let nav = Navigator {
            stack: (*stack).clone(),
        };
        let parent_saved = nav.stack.inner.borrow().entries[0].saved.clone();
        nav.push("child".to_string());
        let detached = parent_saved.remember("stale", || 1u32);
        *detached.borrow_mut() = 2;
        parent_saved.set_result("result", 3u32);
        nav.pop();
        let (_, _, current_saved, _) = nav.stack.top().expect("home");
        assert!(current_saved.map.borrow().get("stale").is_none());
        assert!(current_saved.take_result::<u32>("result").is_none());
    }

    #[test]
    fn stale_entry_scope_cannot_pop_a_new_top() {
        repose_core::runtime::ComposeGuard::begin();
        let stack = remember_back_stack("home".to_string());
        let _hold = repose_core::runtime::ComposeGuard::begin();
        let nav = Navigator {
            stack: (*stack).clone(),
        };
        nav.push("child".to_string());
        let (child_id, child_key, child_saved, child_scope) = nav.stack.top().expect("child");
        let stale = EntryScope {
            id: child_id,
            key: child_key,
            saved: child_saved,
            scope: child_scope,
            nav: nav.clone(),
        };
        nav.push("new-top".to_string());
        assert!(!stale.set_result("stale", 2u32));
        assert!(!stale.pop_with_result("result", 1u32));
        assert_eq!(nav.stack.size(), 3);
    }

    #[test]
    fn result_delivery_invalidates_navigation_observers() {
        repose_core::runtime::ComposeGuard::begin();
        let stack = remember_back_stack("home".to_string());
        let _hold = repose_core::runtime::ComposeGuard::begin();
        let nav = Navigator {
            stack: (*stack).clone(),
        };
        let before = nav.stack.version.get();
        assert!(nav.set_result_for(|key| key == "home", "result", 7u32));
        assert_ne!(nav.stack.version.get(), before);
        let (_, _, saved, _) = nav.stack.top().expect("home");
        assert_eq!(saved.take_result::<u32>("result"), Some(7));
    }

    #[test]
    fn back_handler_restores_after_out_of_order_cleanup() {
        back::reset_for_test();
        let base_called = Rc::new(std::cell::Cell::new(false));
        let base: Rc<dyn Fn() -> bool> = {
            let base_called = base_called.clone();
            Rc::new(move || {
                base_called.set(true);
                false
            })
        };
        let first: Rc<dyn Fn() -> bool> = Rc::new(|| false);
        let second: Rc<dyn Fn() -> bool> = Rc::new(|| false);
        let third_called = Rc::new(std::cell::Cell::new(false));
        let third: Rc<dyn Fn() -> bool> = {
            let third_called = third_called.clone();
            Rc::new(move || {
                third_called.set(true);
                true
            })
        };
        back::set(Some(base));
        assert!(!back::handle());
        assert!(base_called.get());
        back::install(first.clone(), None, "first".into());
        back::install(second.clone(), None, "second".into());
        back::install(third.clone(), None, "third".into());
        back::restore(&second);
        assert!(back::handle());
        assert!(third_called.get());
        third_called.set(false);
        base_called.set(false);
        back::restore(&first);
        assert!(back::handle());
        assert!(third_called.get());
        assert!(!base_called.get());
        back::restore(&third);
        assert!(!back::handle());
        assert!(base_called.get());
        back::reset_for_test();
    }

    #[test]
    fn back_can_handle_uses_the_active_check() {
        back::reset_for_test();
        let root = Rc::new(std::cell::Cell::new(true));
        let check = {
            let root = root.clone();
            Rc::new(move || !root.get())
        };
        back::set_checked(Some(Rc::new(|| false)), Some(check));
        assert!(!back::can_handle());
        root.set(false);
        assert!(back::can_handle());
        back::reset_for_test();
    }

    #[test]
    fn serialization_restores_routes_without_results() {
        repose_core::runtime::ComposeGuard::begin();
        let stack = remember_back_stack("home".to_string());
        let _hold = repose_core::runtime::ComposeGuard::begin();
        let nav = Navigator {
            stack: (*stack).clone(),
        };
        nav.push("details".to_string());
        assert!(nav.set_result_for(|key| key == "home", "result", 9u32));
        let json = nav.stack.to_json();
        nav.stack.from_json(&json);
        let home_saved = nav.stack.inner.borrow().entries[0].saved.clone();
        assert!(home_saved.take_result::<u32>("result").is_none());
    }

    #[test]
    fn replace_does_not_carry_saved_state() {
        repose_core::runtime::ComposeGuard::begin();
        let stack = remember_back_stack("home".to_string());
        let _hold = repose_core::runtime::ComposeGuard::begin();
        let nav = Navigator {
            stack: (*stack).clone(),
        };
        {
            let (_, _, saved, _) = nav.stack.top().expect("top");
            saved.set_result("slot", 42u32);
        }
        nav.replace("other".to_string());
        let (_, _, saved, _) = nav.stack.top().expect("top");
        assert!(
            saved.take_result::<u32>("slot").is_none(),
            "replace must start with fresh SavedState"
        );
    }
}

#[cfg(test)]
mod saved_state_tests {
    use super::*;

    #[test]
    fn a_covered_entry_keeps_its_saved_state() {
        let saved = SavedState::default();
        let slot = saved.remember::<u32>("slot", || 1);
        *slot.borrow_mut() = 42;
        saved.set_current(false);
        assert_eq!(
            *saved.remember::<u32>("slot", || 0).borrow(),
            42,
            "a composed but covered entry keeps its slot"
        );
        let fresh = saved.remember::<u32>("new-slot", || 7);
        assert_eq!(*fresh.borrow(), 7);
        assert!(
            saved.map.borrow().get("new-slot").is_none(),
            "a covered entry creates no new slots"
        );
        saved.set_current(true);
        assert_eq!(*saved.remember::<u32>("new-slot", || 9).borrow(), 9);
    }
}

#[cfg(test)]
mod profile_nav_tests {
    use super::*;
    use repose_core::runtime::ComposeGuard;
    use repose_ui::layout::LayoutEngine;
    use repose_ui::*;
    use std::collections::HashMap;

    fn screen(route: u32) -> View {
        let mut rows: Vec<View> = Vec::new();
        for i in 0..100u32 {
            rows.push(
                Row(Modifier::new().fill_max_width().padding(Dp(4.0))).child((
                    Box(Modifier::new()
                        .size(Dp(24.0), Dp(24.0))
                        .background(Color::from_rgb(60, 120, 220))),
                    Text(format!("route {route} row {i}")),
                )),
            );
        }
        Column(Modifier::new().fill_max_size()).with_children(rows)
    }

    #[test]
    fn nav3_transition_profile() {
        let _guard = ComposeGuard::begin();
        let _scope = Scope::new();
        let stack = remember_back_stack(0u32);
        let mut engine = LayoutEngine::new();
        let mut frame = |stack: &Rc<NavBackStack<u32>>, engine: &mut LayoutEngine| {
            let t = std::time::Instant::now();
            let root = NavDisplay(
                stack.clone(),
                renderer(|scope| screen(*scope.key())),
                None,
                NavTransition::default(),
            );
            let build_ms = (std::time::Instant::now() - t).as_secs_f32() * 1000.0;
            let t = std::time::Instant::now();
            repose_core::animation_driver::tick();
            let tick_ms = (std::time::Instant::now() - t).as_secs_f32() * 1000.0;
            let t = std::time::Instant::now();
            let _ = engine.layout_frame(
                &root,
                (1280, 800),
                &HashMap::new(),
                &Interactions::default(),
                None,
            );
            let total_ms = (std::time::Instant::now() - t).as_secs_f32() * 1000.0;
            (
                build_ms,
                tick_ms,
                total_ms,
                engine.stats.tree_update_time_ms,
                engine.stats.paint_time_ms,
            )
        };
        for _ in 0..10 {
            let _ = frame(&stack, &mut engine);
        }
        Navigator {
            stack: (*stack).clone(),
        }
        .push(1);
        let mut rows = Vec::new();
        for _ in 0..90 {
            rows.push(frame(&stack, &mut engine));
            if !repose_core::animation_driver::is_active() && rows.len() > 2 {
                break;
            }
        }
        let frames_animating = rows.len();
        let peak = |idx: usize| -> f32 {
            rows.iter()
                .map(|r| match idx {
                    0 => r.0,
                    1 => r.1,
                    2 => r.2,
                    3 => r.3,
                    _ => r.4,
                })
                .fold(0.0f32, f32::max)
        };
        let avg = |idx: usize| -> f32 {
            rows.iter()
                .map(|r| match idx {
                    0 => r.0,
                    1 => r.1,
                    2 => r.2,
                    3 => r.3,
                    _ => r.4,
                })
                .sum::<f32>()
                / rows.len().max(1) as f32
        };
        panic!(
            "NAV3 PROFILE: transition_frames={frames_animating} avg_ms(build={:.3} tick={:.3} layout_frame={:.3} tree_update={:.3} paint={:.3}) peak_ms(build={:.3} tick={:.3} layout_frame={:.3} tree_update={:.3} paint={:.3})",
            avg(0),
            avg(1),
            avg(2),
            avg(3),
            avg(4),
            peak(0),
            peak(1),
            peak(2),
            peak(3),
            peak(4),
        );
    }
}
