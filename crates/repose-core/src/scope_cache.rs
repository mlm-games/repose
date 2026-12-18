use std::cell::RefCell;

use rustc_hash::{FxHashMap, FxHashSet};

use crate::View;

struct ScopeFrame {
    key: String,
    children: FxHashSet<String>,
    locals: FxHashMap<usize, u64>,
    animations: FxHashSet<String>,
}

#[derive(Default)]
struct ScopeStat {
    hits: u64,
    runs: u64,
    last_reason: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopeStatSnapshot {
    pub key: String,
    pub hits: u64,
    pub runs: u64,
    pub last_reason: Option<String>,
}

#[derive(Default)]
struct ScopeState {
    stack: RefCell<Vec<String>>,
    current: RefCell<Option<String>>,
    stats: RefCell<FxHashMap<String, ScopeStat>>,
    signal_deps: RefCell<FxHashMap<usize, FxHashSet<String>>>,
    signals_by_scope: RefCell<FxHashMap<String, FxHashSet<usize>>>,
    dirty_epochs: RefCell<FxHashMap<String, u64>>,
    pending_dirty: RefCell<FxHashSet<String>>,
    cached_children: RefCell<FxHashMap<String, FxHashSet<String>>>,
    cached_locals: RefCell<FxHashMap<String, FxHashMap<usize, u64>>>,
    cached_animations: RefCell<FxHashMap<String, FxHashSet<String>>>,
    last_children: RefCell<FxHashMap<String, FxHashSet<String>>>,
    last_locals: RefCell<FxHashMap<String, FxHashMap<usize, u64>>>,
    last_animations: RefCell<FxHashMap<String, FxHashSet<String>>>,
    run_epochs: RefCell<FxHashMap<String, u64>>,
    frames: RefCell<Vec<ScopeFrame>>,
}

thread_local! {
    static SCOPES: ScopeState = ScopeState::default();
}

fn current_scope_stack() -> Vec<String> {
    SCOPES.with(|scopes| {
        let stack = scopes.stack.borrow();
        if stack.is_empty() {
            scopes.current.borrow().iter().cloned().collect()
        } else {
            stack.clone()
        }
    })
}

fn for_each_current_scope(mut f: impl FnMut(&str)) {
    SCOPES.with(|scopes| {
        let stack = scopes.stack.borrow();
        if stack.is_empty() {
            drop(stack);
            let current = scopes.current.borrow().clone();
            if let Some(key) = current {
                f(&key);
            }
        } else {
            for key in stack.iter() {
                f(key);
            }
        }
    });
}

pub fn record_scope_signal_dep(signal: usize) {
    for_each_current_scope(|key| {
        SCOPES.with(|scopes| {
            scopes
                .signal_deps
                .borrow_mut()
                .entry(signal)
                .or_default()
                .insert(key.to_string());
            scopes
                .signals_by_scope
                .borrow_mut()
                .entry(key.to_string())
                .or_default()
                .insert(signal);
        });
    });
}

fn mark_dirty(key: &str) {
    SCOPES.with(|scopes| {
        let mut epochs = scopes.dirty_epochs.borrow_mut();
        let epoch = epochs.entry(key.to_string()).or_insert(0);
        *epoch = epoch.wrapping_add(1);
    });
    let marked = crate::runtime::COMPOSER
        .try_with(|composer| {
            composer
                .try_borrow_mut()
                .ok()
                .map(|mut composer| {
                    if let Some(cache) = composer.scope_caches.get_mut(key) {
                        cache.clean = false;
                    }
                })
                .is_some()
        })
        .unwrap_or(false);
    if !marked {
        let _ = SCOPES.try_with(|scopes| {
            if let Ok(mut pending) = scopes.pending_dirty.try_borrow_mut() {
                pending.insert(key.to_string());
                true
            } else {
                false
            }
        });
        crate::request_frame();
    }
}

pub fn mark_current_scope_dirty() {
    for_each_current_scope(mark_dirty);
}

pub fn mark_current_scope_dirty_for_signal(signal: usize) {
    for_each_current_scope(|key| {
        let dependent = SCOPES.with(|scopes| {
            scopes
                .signal_deps
                .borrow()
                .get(&signal)
                .is_some_and(|keys| keys.contains(key))
        });
        if !dependent {
            mark_dirty(key);
        }
    });
}

pub fn mark_scope_dirty(key: &str) {
    mark_dirty(key);
}

pub fn mark_scope_deps_dirty(signal: usize) {
    SCOPES.with(|scopes| {
        let deps = scopes.signal_deps.borrow();
        if let Some(keys) = deps.get(&signal) {
            for key in keys {
                mark_dirty(key);
            }
        }
    });
}

pub fn with_scope_key<R>(key: &str, function: impl FnOnce() -> R) -> R {
    struct Guard {
        key: String,
    }

    impl Drop for Guard {
        fn drop(&mut self) {
            let _ = SCOPES.try_with(|scopes| {
                let frame = match scopes.frames.try_borrow_mut() {
                    Ok(mut frames) => frames
                        .iter()
                        .rposition(|frame| frame.key == self.key)
                        .map(|index| frames.remove(index)),
                    Err(_) => None,
                };
                if let Some(frame) = frame {
                    if let Ok(mut map) = scopes.last_children.try_borrow_mut() {
                        map.insert(self.key.clone(), frame.children);
                    }
                    if let Ok(mut map) = scopes.last_locals.try_borrow_mut() {
                        map.insert(self.key.clone(), frame.locals);
                    }
                    if let Ok(mut map) = scopes.last_animations.try_borrow_mut() {
                        map.insert(self.key.clone(), frame.animations);
                    }
                }
                if let Ok(mut stack) = scopes.stack.try_borrow_mut()
                    && stack.last() == Some(&self.key)
                {
                    stack.pop();
                }
                if let Ok(mut current) = scopes.current.try_borrow_mut() {
                    *current = scopes
                        .stack
                        .try_borrow()
                        .ok()
                        .and_then(|stack| stack.last().cloned());
                }
            });
        }
    }

    let key = key.to_string();
    SCOPES.with(|scopes| {
        let parent = scopes.stack.borrow().last().cloned();
        if let Some(parent) = parent
            && let Ok(mut frames) = scopes.frames.try_borrow_mut()
            && let Some(frame) = frames.last_mut()
            && frame.key == parent
        {
            frame.children.insert(key.clone());
        }
        scopes.stack.borrow_mut().push(key.clone());
        *scopes.current.borrow_mut() = Some(key.clone());
        scopes.frames.borrow_mut().push(ScopeFrame {
            key: key.clone(),
            children: FxHashSet::default(),
            locals: FxHashMap::default(),
            animations: FxHashSet::default(),
        })
    });
    let _guard = Guard { key };
    function()
}

pub fn record_scope_local_read(local: usize, value: u64) {
    let _ = SCOPES.try_with(|scopes| {
        if let Ok(mut frames) = scopes.frames.try_borrow_mut()
            && let Some(frame) = frames.last_mut()
        {
            frame.locals.insert(local, value);
        }
    });
}

pub fn record_scope_animation_key(key: &str) {
    let _ = SCOPES.try_with(|scopes| {
        if let Ok(mut frames) = scopes.frames.try_borrow_mut()
            && let Some(frame) = frames.last_mut()
        {
            frame.animations.insert(key.to_string());
        }
    });
}

fn clear_scope_signal_deps(key: &str) {
    SCOPES.with(|scopes| {
        if let Some(signals) = scopes.signals_by_scope.borrow_mut().remove(key) {
            let mut deps = scopes.signal_deps.borrow_mut();
            for signal in signals {
                if let Some(scopes) = deps.get_mut(&signal) {
                    scopes.remove(key);
                    if scopes.is_empty() {
                        deps.remove(&signal);
                    }
                }
            }
        }
    });
}

pub fn clear_scope_deps(key: &str) {
    clear_scope_signal_deps(key);
    SCOPES.with(|scopes| {
        let epoch = scopes.dirty_epochs.borrow().get(key).copied().unwrap_or(0);
        scopes
            .run_epochs
            .borrow_mut()
            .insert(key.to_string(), epoch);
    });
}

pub struct ScopeCache {
    pub input_hash: u64,
    pub view: View,
    pub slot_delta: usize,
    pub clean: bool,
}

fn collect_view_scope_keys(view: &View, keys: &mut FxHashSet<String>) {
    if let Some(key) = &view.scope_key {
        keys.insert(key.clone());
    }
    for child in &view.children {
        collect_view_scope_keys(child, keys);
    }
}

fn view_has_nested_scope(view: &View, parent_key: &str) -> bool {
    if view
        .scope_key
        .as_deref()
        .is_some_and(|scope_key| scope_key != parent_key)
    {
        return true;
    }
    view.children
        .iter()
        .any(|child| view_has_nested_scope(child, parent_key))
}

fn has_cached_scope_children(key: &str) -> bool {
    let cached = SCOPES.with(|scopes| {
        scopes
            .cached_children
            .borrow()
            .get(key)
            .is_some_and(|children| !children.is_empty())
    });
    if cached {
        return true;
    }
    crate::runtime::COMPOSER
        .try_with(|composer| {
            composer.try_borrow().ok().is_some_and(|composer| {
                composer
                    .scope_caches
                    .get(key)
                    .is_some_and(|cache| view_has_nested_scope(&cache.view, key))
            })
        })
        .ok()
        .unwrap_or(false)
}

fn cached_scope_children(key: &str) -> FxHashSet<String> {
    let mut children = SCOPES.with(|scopes| {
        scopes
            .cached_children
            .borrow()
            .get(key)
            .cloned()
            .unwrap_or_default()
    });
    if children.is_empty() {
        let _ = crate::runtime::COMPOSER.try_with(|composer| {
            if let Ok(composer) = composer.try_borrow()
                && let Some(cache) = composer.scope_caches.get(key)
            {
                let mut keys = FxHashSet::default();
                collect_view_scope_keys(&cache.view, &mut keys);
                keys.remove(key);
                children.extend(keys);
            }
        });
    }
    children
}

fn cached_locals_changed(key: &str) -> bool {
    SCOPES.with(|scopes| {
        scopes
            .cached_locals
            .borrow()
            .get(key)
            .is_some_and(|values| {
                values
                    .iter()
                    .any(|(local, value)| crate::locals::local_fingerprint(*local) != *value)
            })
    })
}

fn record_scope_stat(key: &str, run: bool, reason: Option<&'static str>) {
    let _ = SCOPES.try_with(|scopes| {
        if let Ok(mut stats) = scopes.stats.try_borrow_mut() {
            let stat = stats.entry(key.to_string()).or_default();
            if run {
                stat.runs += 1;
            } else {
                stat.hits += 1;
            }
            stat.last_reason = reason;
        }
    });
}

pub fn should_run(key: &str, input_hash: u64) -> bool {
    let (run, reason) = if SCOPES.with(|scopes| scopes.pending_dirty.borrow().contains(key)) {
        (true, Some("pending_dirty"))
    } else if has_cached_scope_children(key) {
        (true, Some("cached_children"))
    } else {
        let locals_changed = cached_locals_changed(key);
        crate::runtime::COMPOSER.with(|composer| {
            let composer = composer.borrow();
            match composer.scope_caches.get(key) {
                Some(cache) => {
                    let reason = if !cache.clean {
                        Some("dirty")
                    } else if cache.input_hash != input_hash {
                        Some("input_changed")
                    } else if locals_changed {
                        Some("locals_changed")
                    } else {
                        None
                    };
                    (reason.is_some(), reason)
                }
                None => (true, Some("uncached")),
            }
        })
    };
    record_scope_stat(key, run, reason);
    run
}

/// Per-scope hit/run counters, sorted by runs descending then key. Empty
/// until scopes have been evaluated; grows with distinct scope keys.
pub fn scope_stats() -> Vec<ScopeStatSnapshot> {
    let mut out: Vec<ScopeStatSnapshot> = SCOPES.with(|scopes| {
        scopes
            .stats
            .borrow()
            .iter()
            .map(|(key, stat)| ScopeStatSnapshot {
                key: key.clone(),
                hits: stat.hits,
                runs: stat.runs,
                last_reason: stat.last_reason.map(str::to_string),
            })
            .collect()
    });
    out.sort_by(|a, b| b.runs.cmp(&a.runs).then_with(|| a.key.cmp(&b.key)));
    out
}

pub fn scope_totals() -> (u64, u64) {
    SCOPES.with(|scopes| {
        scopes
            .stats
            .borrow()
            .values()
            .fold((0u64, 0u64), |(hits, runs), stat| {
                (hits + stat.hits, runs + stat.runs)
            })
    })
}

pub fn reset_scope_stats() {
    let _ = SCOPES.try_with(|scopes| {
        if let Ok(mut stats) = scopes.stats.try_borrow_mut() {
            stats.clear();
        }
    });
}

pub fn current_scope_key() -> Option<String> {
    SCOPES.with(|scopes| scopes.current.borrow().clone())
}

pub fn validate_scope_key(key: &str) {
    assert!(!key.is_empty(), "scope keys must not be empty");
    assert!(
        crate::runtime::scope_owner_token(Some(key)) != crate::runtime::scope_owner_token(None),
        "scope keys must not use the private root owner sentinel"
    );
}

fn record_cached_child(key: &str) {
    let _ = SCOPES.try_with(|scopes| {
        if let Ok(mut frames) = scopes.frames.try_borrow_mut()
            && let Some(frame) = frames.last_mut()
        {
            frame.children.insert(key.to_string());
        }
    });
}

fn restore_cached_deps(key: &str) {
    fn visit(key: &str, ancestors: &[String], seen: &mut FxHashSet<String>) {
        if !seen.insert(key.to_string()) {
            return;
        }
        let mut path = ancestors.to_vec();
        if !path.iter().any(|entry| entry == key) {
            path.push(key.to_string());
        }
        let signals = SCOPES.with(|scopes| scopes.signals_by_scope.borrow().get(key).cloned());
        if let Some(signals) = signals {
            for signal in signals {
                record_signal_for_keys(signal, &path);
            }
        }
        for child in cached_scope_children(key) {
            visit(&child, &path, seen);
        }
    }

    fn record_signal_for_keys(signal: usize, keys: &[String]) {
        SCOPES.with(|scopes| {
            let mut deps = scopes.signal_deps.borrow_mut();
            for key in keys {
                deps.entry(signal).or_default().insert(key.clone());
            }
        });
        SCOPES.with(|scopes| {
            let mut map = scopes.signals_by_scope.borrow_mut();
            for key in keys {
                map.entry(key.clone()).or_default().insert(signal);
            }
        });
    }

    let ancestors = current_scope_stack();
    visit(key, &ancestors, &mut FxHashSet::default());
}

fn mark_scope_live(key: &str) {
    mark_scopes(key, false);
}

/// A scope served from cache did not re-run, so the keyed slots its body would
/// have read were never touched this frame. Record that, so
/// `take_dead_keyed_slots` can tell "unread because cached" apart from "unread
/// because abandoned" and only collect the latter.
fn mark_scope_cache_preserved(key: &str) {
    mark_scopes(key, true);
}

fn mark_scopes(key: &str, cache_preserved: bool) {
    let mut pending = vec![key.to_string()];
    let mut seen = FxHashSet::default();
    while let Some(current) = pending.pop() {
        if !seen.insert(current.clone()) {
            continue;
        }
        let children = cached_scope_children(&current);
        let exists = crate::runtime::COMPOSER.with(|composer| {
            let mut composer = composer.borrow_mut();
            let exists = composer.scope_caches.contains_key(&current);
            if exists {
                composer.live_scope_keys.insert(current.clone());
                composer
                    .live_keyed_owners
                    .insert(crate::runtime::scope_owner_token(Some(&current)));
                if cache_preserved {
                    composer
                        .cache_preserved_owners
                        .insert(crate::runtime::scope_owner_token(Some(&current)));
                }
            }
            exists
        });
        if exists {
            let animations = SCOPES.with(|scopes| {
                scopes
                    .cached_animations
                    .borrow()
                    .get(&current)
                    .cloned()
                    .unwrap_or_default()
            });
            for animation in animations {
                crate::animation_driver::touch_cached(&animation, &current);
            }
            pending.extend(children);
        }
    }
}

pub fn get_cached(key: &str, _scheduler: &mut crate::runtime::Scheduler) -> View {
    let (slot_delta, view) = crate::runtime::COMPOSER.with(|composer| {
        let composer = composer.borrow();
        let cache = composer
            .scope_caches
            .get(key)
            .expect("scope_cache::get_cached called but no cache entry found");
        (cache.slot_delta, cache.view.clone())
    });
    crate::runtime::COMPOSER.with(|composer| composer.borrow_mut().cursor += slot_delta);
    record_cached_child(key);
    restore_cached_deps(key);
    mark_scope_live(key);
    mark_scope_cache_preserved(key);
    view
}

pub fn set_cache(key: &str, input_hash: u64, view: View, slot_delta: usize) {
    let dirty_before = SCOPES.with(|scopes| scopes.run_epochs.borrow().get(key).copied());
    let clean = dirty_before.is_none_or(|before| dirty_generation(key) == before);
    set_cache_inner(key, input_hash, view, slot_delta, clean);
}

pub fn dirty_generation(key: &str) -> u64 {
    SCOPES.with(|scopes| scopes.dirty_epochs.borrow().get(key).copied().unwrap_or(0))
}

pub fn set_cache_preserving_dirty(
    key: &str,
    input_hash: u64,
    view: View,
    slot_delta: usize,
    dirty_before: u64,
) {
    let clean = dirty_generation(key) == dirty_before;
    set_cache_inner(key, input_hash, view, slot_delta, clean);
}

fn set_cache_inner(key: &str, input_hash: u64, view: View, slot_delta: usize, clean: bool) {
    let (children, locals, animations) = SCOPES.with(|scopes| {
        (
            scopes
                .last_children
                .borrow_mut()
                .remove(key)
                .unwrap_or_default(),
            scopes
                .last_locals
                .borrow_mut()
                .remove(key)
                .unwrap_or_default(),
            scopes
                .last_animations
                .borrow_mut()
                .remove(key)
                .unwrap_or_default(),
        )
    });
    let old_cache = crate::runtime::COMPOSER.with(|composer| {
        let mut composer = composer.borrow_mut();
        composer.scope_caches.insert(
            key.to_string(),
            ScopeCache {
                input_hash,
                view,
                slot_delta,
                clean,
            },
        )
    });
    drop(old_cache);
    SCOPES.with(|scopes| {
        let mut map = scopes.cached_children.borrow_mut();
        if children.is_empty() {
            map.remove(key);
        } else {
            map.insert(key.to_string(), children);
        }
    });
    SCOPES.with(|scopes| {
        let mut map = scopes.cached_locals.borrow_mut();
        if locals.is_empty() {
            map.remove(key);
        } else {
            map.insert(key.to_string(), locals);
        }
    });
    SCOPES.with(|scopes| {
        let mut map = scopes.cached_animations.borrow_mut();
        if animations.is_empty() {
            map.remove(key);
        } else {
            map.insert(key.to_string(), animations);
        }
    });
    SCOPES.with(|scopes| {
        scopes.run_epochs.borrow_mut().remove(key);
        scopes.pending_dirty.borrow_mut().remove(key);
    });
    mark_scope_live(key);
}

/// Release composition bookkeeping for an isolated scope without a cached view.
pub(crate) fn forget_uncached_scope(key: &str) {
    let _ = SCOPES.try_with(|scopes| {
        if let Some(signals) = scopes.signals_by_scope.borrow_mut().remove(key) {
            let mut deps = scopes.signal_deps.borrow_mut();
            for signal in signals {
                if let Some(scopes) = deps.get_mut(&signal) {
                    scopes.remove(key);
                    if scopes.is_empty() {
                        deps.remove(&signal);
                    }
                }
            }
        }
        scopes.dirty_epochs.borrow_mut().remove(key);
        scopes.pending_dirty.borrow_mut().remove(key);
        scopes.run_epochs.borrow_mut().remove(key);
        scopes.last_children.borrow_mut().remove(key);
        scopes.last_locals.borrow_mut().remove(key);
        scopes.last_animations.borrow_mut().remove(key);
    });
    crate::animation_driver::release_scope(key);
}

pub fn gc_dead_scopes() {
    let (dead_scopes, dead_keyed, removed_caches) = crate::runtime::COMPOSER.with(|composer| {
        let mut composer = composer.borrow_mut();
        let dead_scopes: Vec<String> = composer
            .scope_caches
            .keys()
            .filter(|key| !composer.live_scope_keys.contains(*key))
            .cloned()
            .collect();
        let mut dead_keyed = crate::runtime::take_dead_keyed_slots(&mut composer);
        dead_keyed
            .sort_by_key(|(key, _)| std::cmp::Reverse(crate::runtime::keyed_disposer_order(key)));
        let mut removed_caches = Vec::with_capacity(dead_scopes.len());
        for key in &dead_scopes {
            if let Some(cache) = composer.scope_caches.remove(key) {
                removed_caches.push(cache);
            }
        }
        composer.live_scope_keys.clear();
        composer.live_keyed_owners.clear();
        composer.live_keyed_keys.clear();
        composer.cache_preserved_owners.clear();
        composer.live_scope_keys.insert(String::new());
        composer
            .live_keyed_owners
            .insert(crate::runtime::scope_owner_token(None));
        (dead_scopes, dead_keyed, removed_caches)
    });

    drop(removed_caches);

    for key in dead_scopes {
        forget_uncached_scope(&key);
        SCOPES.with(|scopes| {
            scopes.cached_children.borrow_mut().remove(&key);
            scopes.cached_locals.borrow_mut().remove(&key);
            scopes.cached_animations.borrow_mut().remove(&key);
            scopes.stats.borrow_mut().remove(&key);
            scopes.run_epochs.borrow_mut().remove(&key);
        });
    }

    for (key, _slot) in &dead_keyed {
        clear_scope_signal_deps(key);
        if let Some(disposer) = crate::runtime::take_keyed_disposer(key) {
            crate::runtime::run_keyed_disposer(disposer);
        }
    }
    drop(dead_keyed);
}

pub fn touch_live_cached_animations() {
    let live = crate::runtime::COMPOSER
        .try_with(|composer| {
            composer
                .try_borrow()
                .ok()
                .map(|composer| composer.live_scope_keys.clone())
        })
        .ok()
        .flatten()
        .unwrap_or_default();
    for key in live {
        for animation in cached_animation_keys(&key) {
            crate::animation_driver::touch_cached(&animation, &key);
        }
    }
}

pub fn cached_animation_keys(key: &str) -> Vec<String> {
    SCOPES
        .with(|scopes| {
            scopes
                .cached_animations
                .borrow()
                .get(key)
                .map(|keys| keys.iter().cloned().collect())
        })
        .unwrap_or_default()
}

pub fn clear_all_scope_deps() {
    SCOPES.with(|scopes| {
        scopes.signal_deps.borrow_mut().clear();
        scopes.signals_by_scope.borrow_mut().clear();
        scopes.dirty_epochs.borrow_mut().clear();
        scopes.pending_dirty.borrow_mut().clear();
        scopes.cached_children.borrow_mut().clear();
        scopes.cached_locals.borrow_mut().clear();
        scopes.cached_animations.borrow_mut().clear();
        scopes.last_children.borrow_mut().clear();
        scopes.last_locals.borrow_mut().clear();
        scopes.last_animations.borrow_mut().clear();
        scopes.run_epochs.borrow_mut().clear();
        scopes.frames.borrow_mut().clear();
        scopes.stack.borrow_mut().clear();
        *scopes.current.borrow_mut() = None;
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::signal;

    fn reset_maps() {
        clear_all_scope_deps();
    }

    #[test]
    fn scope_deps_deduplicate_keys() {
        reset_maps();
        let signal = signal(0);
        with_scope_key("dedupe_scope", || {
            let _ = signal.get();
            let _ = signal.get();
        });
        SCOPES.with(|scopes| {
            assert_eq!(
                scopes
                    .signal_deps
                    .borrow()
                    .get(&signal.id())
                    .map(FxHashSet::len),
                Some(1)
            );
        });
        clear_scope_deps("dedupe_scope");
        SCOPES.with(|scopes| assert!(scopes.signal_deps.borrow().is_empty()));
    }

    #[test]
    fn nested_scope_reads_dirty_ancestors() {
        reset_maps();
        let signal = signal(0);
        with_scope_key("outer", || {
            with_scope_key("inner", || {
                let _ = signal.get();
            });
        });
        signal.set(1);
        assert_eq!(dirty_generation("outer"), 1);
        assert_eq!(dirty_generation("inner"), 1);
    }
}
