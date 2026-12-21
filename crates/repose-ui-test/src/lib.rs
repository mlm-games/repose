use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use repose_app::{ReposeRuntime, compose_frame_inner_with_ancestors};
use repose_core::animation::{ManualClock, SystemClock, set_clock};
use repose_core::animation_driver;
use repose_core::input::{Key, KeyEvent, KeyEventType, Modifiers, PointerButton};
use repose_core::runtime::{Frame, Scheduler, SemNode};
use repose_core::semantics::Role;
use repose_core::{Modifier, Rect, Vec2, View};
use repose_ui::{hit_region_transformed_origin, hit_test_frame_path};

const FRAME_INTERVAL: Duration = Duration::from_millis(16);
const EVENT_INTERVAL: Duration = Duration::from_millis(16);
const MAX_IDLE_FRAMES: usize = 600;

struct UiTestInner {
    runtime: ReposeRuntime,
    size: (u32, u32),
    scale: f32,
    pressed: HashSet<u64>,
    frame: Option<Rc<Frame>>,
}

/// Deterministic, headless driver for a Repose view tree.
///
/// Time only moves when asked: [`pump`](Self::pump),
/// [`advance_time_by`](Self::advance_time_by) and
/// [`advance_until_idle`](Self::advance_until_idle) are the frame clock.
/// Animations read a [`ManualClock`], so springs and transitions behave the
/// same on every run instead of depending on wall-clock speed.
pub struct UiTest {
    clock: ManualClock,
    content: RefCell<Box<dyn FnMut() -> View>>,
    inner: RefCell<UiTestInner>,
    auto_advance: Cell<bool>,
    next_pointer: Cell<u64>,
}

impl UiTest {
    /// Compose `content` once at `size_px` with a fresh layout engine.
    pub fn new(size_px: (u32, u32), content: impl FnMut() -> View + 'static) -> Self {
        Self::new_with_scale(size_px, 1.0, content)
    }

    /// Like [`new`](Self::new) at an explicit density scale.
    pub fn new_with_scale(
        size_px: (u32, u32),
        scale: f32,
        content: impl FnMut() -> View + 'static,
    ) -> Self {
        repose_core::runtime::shutdown_composition();
        repose_ui::reset_layout_engine();

        let clock = ManualClock::new(web_time::Instant::now());
        set_clock(Box::new(clock.clone()));

        let mut runtime = ReposeRuntime::new();
        runtime.set_viewport_and_scale(size_px.0, size_px.1, scale);
        runtime.sched.size = size_px;

        let test = Self {
            clock,
            content: RefCell::new(Box::new(content)),
            inner: RefCell::new(UiTestInner {
                runtime,
                size: size_px,
                scale,
                pressed: HashSet::new(),
                frame: None,
            }),
            auto_advance: Cell::new(false),
            next_pointer: Cell::new(0),
        };
        test.pump_now();
        test
    }

    /// Viewport size in physical px.
    pub fn size(&self) -> (u32, u32) {
        self.inner.borrow().size
    }

    /// Density scale the tree is composed at.
    pub fn scale(&self) -> f32 {
        self.inner.borrow().scale
    }

    /// Resize the viewport and compose immediately.
    pub fn set_viewport(&self, width_px: u32, height_px: u32) {
        let mut inner = self.inner.borrow_mut();
        inner.size = (width_px, height_px);
        let scale = inner.scale;
        inner
            .runtime
            .set_viewport_and_scale(width_px, height_px, scale);
        drop(inner);
        self.pump_now();
    }

    /// Whether a plain [`pump`](Self::pump) advances the clock by one frame.
    /// Defaults to `false`; deterministic tests advance time explicitly.
    pub fn set_auto_advance(&self, enabled: bool) {
        self.auto_advance.set(enabled);
    }

    pub fn auto_advance(&self) -> bool {
        self.auto_advance.get()
    }

    /// Compose one frame at the current clock value.
    pub fn pump(&self) {
        if self.auto_advance.get() {
            self.clock.advance(FRAME_INTERVAL);
        }
        self.pump_now();
    }

    /// Advance the animation clock by `duration`, composing on every frame step.
    pub fn advance_time_by(&self, duration: Duration) {
        if duration.is_zero() {
            self.pump_now();
            return;
        }
        let mut remaining = duration;
        while !remaining.is_zero() {
            let step = remaining.min(FRAME_INTERVAL);
            self.clock.advance(step);
            self.pump_now();
            remaining = remaining.saturating_sub(step);
        }
    }

    /// Advance the clock by one frame at a time, returning the frame composed
    /// after each step. Frame `i` was composed at `index + i + 1` frame times
    /// after the frame current on entry, so a sequence can be compared
    /// frame-by-frame the way Compose's `advanceTimeByFrame` loops are.
    pub fn advance_frames(&self, frames: u32) -> Vec<Rc<Frame>> {
        let mut out = Vec::with_capacity(frames as usize);
        for _ in 0..frames {
            self.clock.advance(FRAME_INTERVAL);
            self.pump_now();
            out.push(self.frame());
        }
        out
    }

    /// Compose frames until no animation driver tick is registered.
    ///
    /// Panics after roughly ten simulated seconds so an endless animation
    /// fails the test instead of hanging it.
    pub fn advance_until_idle(&self) {
        self.pump_now();
        let mut frames = 0;
        while animation_driver::is_active() {
            self.clock.advance(FRAME_INTERVAL);
            self.pump_now();
            frames += 1;
            assert!(
                frames < MAX_IDLE_FRAMES,
                "advance_until_idle did not settle after {MAX_IDLE_FRAMES} frames"
            );
        }
    }

    pub fn is_idle(&self) -> bool {
        !animation_driver::is_active()
    }

    /// Advance until the driver is idle and the scene stops changing between
    /// frames (motion that starts new motion, such as focus scrolls, settles
    /// too). Panics after roughly ten simulated seconds.
    pub fn advance_until_settled(&self) {
        self.pump_now();
        let mut last = scene_fingerprint(&self.frame());
        for _ in 0..MAX_IDLE_FRAMES {
            self.clock.advance(FRAME_INTERVAL);
            self.pump_now();
            let fp = scene_fingerprint(&self.frame());
            let stable = fp == last && !animation_driver::is_active();
            last = fp;
            if stable {
                return;
            }
        }
        panic!(
            "advance_until_settled did not stabilize after {MAX_IDLE_FRAMES} frames \
             (driver_active={})",
            animation_driver::is_active()
        );
    }

    /// Process-wide count of composed frames (see
    /// [`repose_core::runtime::composition_count`]). Parallel tests share the
    /// counter, so compare deltas rather than absolutes.
    pub fn composition_count(&self) -> u64 {
        repose_core::runtime::composition_count()
    }

    pub fn reset_composition_count(&self) {
        repose_core::runtime::reset_composition_count();
    }

    /// Per-`scope!` hit/run counters for the current thread, busiest first.
    pub fn scope_stats(&self) -> Vec<repose_core::scope_cache::ScopeStatSnapshot> {
        repose_core::scope_cache::scope_stats()
    }

    pub fn reset_scope_stats(&self) {
        repose_core::scope_cache::reset_scope_stats();
    }

    fn semantics_forest(
        &self,
    ) -> (
        Rc<Frame>,
        Vec<usize>,
        std::collections::HashMap<u64, Vec<usize>>,
    ) {
        let frame = self.frame();
        let nodes = &frame.semantics_nodes;
        let mut children: std::collections::HashMap<u64, Vec<usize>> =
            std::collections::HashMap::new();
        let known: HashSet<u64> = nodes.iter().map(|n| n.id).collect();
        let mut roots: Vec<usize> = Vec::new();
        for (i, node) in nodes.iter().enumerate() {
            match node.parent {
                Some(p) if known.contains(&p) => children.entry(p).or_default().push(i),
                _ => roots.push(i),
            }
        }
        (frame, roots, children)
    }

    /// Indented semantics tree of the latest frame, for failure messages and
    /// debugging. Capped at 500 lines.
    pub fn dump_semantics_tree(&self) -> String {
        let (frame, roots, children) = self.semantics_forest();
        let nodes = &frame.semantics_nodes;
        let mut out = String::from("semantics tree:\n");
        let mut lines = 0usize;
        let mut stack: Vec<(usize, usize)> = roots.iter().rev().map(|&i| (i, 0)).collect();
        while let Some((i, depth)) = stack.pop() {
            if lines >= 500 {
                out.push_str("  ... truncated\n");
                break;
            }
            let node = &nodes[i];
            lines += 1;
            out.push_str(&format!(
                "{}[{}] {:?} label={:?} value={:?} tag={:?} rect=({:.0},{:.0} {:.0}x{:.0}) enabled={} hidden={}\n",
                "  ".repeat(depth),
                node.id,
                node.role,
                node.label,
                node.value,
                node.test_tag,
                node.rect.x,
                node.rect.y,
                node.rect.w,
                node.rect.h,
                node.enabled,
                node.hidden,
            ));
            if let Some(kids) = children.get(&node.id) {
                for &kid in kids.iter().rev() {
                    stack.push((kid, depth + 1));
                }
            }
        }
        out
    }

    /// Structured semantics dump (JSON object with a flat `nodes` array in
    /// tree order), for machine consumption by agents and tooling. Capped at
    /// 500 nodes (`truncated` flags the cap).
    pub fn dump_semantics_tree_json(&self) -> String {
        let (frame, roots, children) = self.semantics_forest();
        let nodes = &frame.semantics_nodes;
        let opt_str = |v: &Option<String>| match v {
            Some(s) => format!("\"{}\"", json_escape(s)),
            None => "null".to_string(),
        };
        let mut parts: Vec<String> = Vec::new();
        let mut truncated = false;
        let mut stack: Vec<(usize, usize)> = roots.iter().rev().map(|&i| (i, 0)).collect();
        while let Some((i, depth)) = stack.pop() {
            if parts.len() >= 500 {
                truncated = true;
                break;
            }
            let node = &nodes[i];
            parts.push(format!(
                "{{\"id\":{},\"parent\":{},\"depth\":{},\"role\":{:?},\"label\":{},\"value\":{},\"tag\":{},\"rect\":[{:.1},{:.1},{:.1},{:.1}],\"enabled\":{},\"hidden\":{}}}",
                node.id,
                node.parent.map_or_else(|| "null".to_string(), |p| p.to_string()),
                depth,
                format!("{:?}", node.role),
                opt_str(&node.label),
                opt_str(&node.value),
                opt_str(&node.test_tag),
                node.rect.x,
                node.rect.y,
                node.rect.w,
                node.rect.h,
                node.enabled,
                node.hidden,
            ));
            if let Some(kids) = children.get(&node.id) {
                for &kid in kids.iter().rev() {
                    stack.push((kid, depth + 1));
                }
            }
        }
        format!(
            "{{\"nodes\":[{}],\"truncated\":{}}}",
            parts.join(","),
            truncated
        )
    }

    /// Replay a line-based interaction script against the virtual clock.
    /// One directive per line (`#` comments and blank lines ignored):
    /// `wait <ms>`, `pump [n]`, `click <x> <y>`, `swipe <x1> <y1> <x2> <y2>`,
    /// `key <name|char:c>`, `type <text>`, `assert_text <text>`,
    /// `assert_tag <tag>`, `assert_absent_tag <tag>`.
    /// Coordinates are window-space px. Returns the first error with its
    /// 1-based line number instead of panicking.
    pub fn run_script(&self, script: &str) -> Result<(), String> {
        for (idx, raw) in script.lines().enumerate() {
            let line_no = idx + 1;
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let err = |msg: String| Err(format!("script line {line_no}: {msg}"));
            let mut words = line.splitn(2, char::is_whitespace);
            let cmd = words.next().unwrap_or_default();
            let rest = words.next().unwrap_or("").trim();
            let nums = |n: usize, err_line: &str| -> Result<Vec<f32>, String> {
                let vals: Vec<f32> = rest
                    .split_whitespace()
                    .map(|w| w.parse::<f32>())
                    .collect::<Result<_, _>>()
                    .map_err(|_| format!("script line {line_no}: {err_line}"))?;
                if vals.len() != n {
                    return Err(format!("script line {line_no}: {err_line}"));
                }
                Ok(vals)
            };
            match cmd {
                "wait" => {
                    let v = nums(1, "wait expects <ms>")?;
                    self.advance_time_by(Duration::from_millis(v[0] as u64));
                }
                "pump" => {
                    let n: u32 = if rest.is_empty() {
                        1
                    } else {
                        rest.parse()
                            .map_err(|_| format!("script line {line_no}: pump expects [count]"))?
                    };
                    self.advance_frames(n);
                }
                "click" => {
                    let v = nums(2, "click expects <x> <y>")?;
                    let pointer = self.next_pointer();
                    let pos = Vec2 { x: v[0], y: v[1] };
                    self.touch_press(pointer, pos);
                    self.touch_release(pointer, pos);
                    self.pump_now();
                }
                "swipe" => {
                    let v = nums(4, "swipe expects <x1> <y1> <x2> <y2>")?;
                    self.swipe_at(Vec2 { x: v[0], y: v[1] }, Vec2 { x: v[2], y: v[3] });
                }
                "key" => {
                    let Some(key) = parse_script_key(rest) else {
                        return err(format!("unknown key {rest:?}"));
                    };
                    self.press_key(key);
                }
                "type" => {
                    self.type_text(rest);
                }
                "assert_text" => {
                    if self.on_node_with_text(rest).fetch_all().is_empty() {
                        return err(format!("no node with text {rest:?}"));
                    }
                }
                "assert_tag" => {
                    if self.on_node_with_tag(rest).fetch_all().is_empty() {
                        return err(format!("no node with tag {rest:?}"));
                    }
                }
                "assert_absent_tag" => {
                    if !self.on_node_with_tag(rest).fetch_all().is_empty() {
                        return err(format!("node with tag {rest:?} still present"));
                    }
                }
                other => return err(format!("unknown directive {other:?}")),
            }
        }
        Ok(())
    }

    /// Audit the latest frame's semantics for accessibility problems.
    pub fn audit_accessibility(&self) -> Vec<AccessibilityIssue> {
        let frame = self.frame();
        let nodes = &frame.semantics_nodes;
        let mut by_id: std::collections::HashMap<u64, usize> = std::collections::HashMap::new();
        for (i, n) in nodes.iter().enumerate() {
            by_id.insert(n.id, i);
        }
        let mut clickable: HashSet<u64> = HashSet::new();
        let mut hit_rects: std::collections::HashMap<u64, Rect> = std::collections::HashMap::new();
        for hit in &frame.hit_regions {
            hit_rects.entry(hit.id).or_insert(hit.rect);
            if hit.on_click.is_some() {
                clickable.insert(hit.id);
            }
        }
        let interactive = |node: &SemNode| {
            clickable.contains(&node.id)
                || matches!(
                    node.role,
                    Role::Button
                        | Role::Tab
                        | Role::TextField
                        | Role::Checkbox
                        | Role::RadioButton
                        | Role::Switch
                        | Role::Slider
                        | Role::DropdownList
                        | Role::ValuePicker
                        | Role::Carousel
                )
        };
        let spoken = |idx: usize| spoken_name(nodes, &by_id, idx);
        let mut issues = Vec::new();
        let min_target = 24.0 * self.scale();
        for (i, node) in nodes.iter().enumerate() {
            if node.hidden || !interactive(node) {
                continue;
            }
            if spoken(i).is_empty() {
                issues.push(AccessibilityIssue {
                    kind: AccessibilityIssueKind::NoName,
                    node_id: node.id,
                    detail: format!("{:?} control has no accessible name", node.role),
                });
            }
            let rect = hit_rects.get(&node.id).copied().unwrap_or(node.rect);
            if rect.w < min_target - 0.01 || rect.h < min_target - 0.01 {
                issues.push(AccessibilityIssue {
                    kind: AccessibilityIssueKind::SmallTarget,
                    node_id: node.id,
                    detail: format!(
                        "touch target {:.0}x{:.0}px is below {:.0}px minimum",
                        rect.w, rect.h, min_target
                    ),
                });
            }
        }
        let mut sibling_groups: std::collections::HashMap<Option<u64>, Vec<usize>> =
            std::collections::HashMap::new();
        for (i, node) in nodes.iter().enumerate() {
            sibling_groups.entry(node.parent).or_default().push(i);
        }
        for (_, group) in &sibling_groups {
            let mut names: std::collections::HashMap<String, Vec<usize>> =
                std::collections::HashMap::new();
            for &i in group {
                if !nodes[i].hidden && interactive(&nodes[i]) {
                    let name = spoken(i);
                    if !name.is_empty() {
                        names.entry(name).or_default().push(i);
                    }
                }
            }
            for (name, members) in &names {
                if members.len() > 1 {
                    for &i in members {
                        issues.push(AccessibilityIssue {
                            kind: AccessibilityIssueKind::SameName,
                            node_id: nodes[i].id,
                            detail: format!("siblings share the name {name:?}"),
                        });
                    }
                }
            }
            let indexed: Vec<(usize, f32)> = group
                .iter()
                .filter_map(|&i| nodes[i].traversal_index.map(|t| (i, t)))
                .collect();
            for pair in indexed.windows(2) {
                if pair[1].1 <= pair[0].1 {
                    issues.push(AccessibilityIssue {
                        kind: AccessibilityIssueKind::OutOfOrder,
                        node_id: nodes[pair[1].0].id,
                        detail: format!(
                            "traversal_index {} follows {} among siblings",
                            pair[1].1, pair[0].1
                        ),
                    });
                    break;
                }
            }
        }
        issues
    }

    /// Panic if [`audit_accessibility`](Self::audit_accessibility) finds issues.
    pub fn assert_accessible(&self) -> &Self {
        let issues = self.audit_accessibility();
        assert!(
            issues.is_empty(),
            "accessibility issues found:\n{}\n{}",
            issues
                .iter()
                .map(|i| format!("  [{:?}] node {}: {}", i.kind, i.node_id, i.detail))
                .collect::<Vec<_>>()
                .join("\n"),
            self.dump_semantics_tree()
        );
        self
    }

    /// The most recently composed frame.
    pub fn frame(&self) -> Rc<Frame> {
        self.inner
            .borrow()
            .frame
            .clone()
            .expect("UiTest composes a frame on creation")
    }

    /// Render the latest frame offscreen and read back RGBA pixels.
    /// Returns `None` when no GPU adapter is available (headless CI without
    /// a driver) or on wasm, where blocking readback cannot run. Requires
    /// the `screenshot` feature.
    #[cfg(feature = "screenshot")]
    pub fn try_render_rgba(&self) -> Option<Screenshot> {
        use repose_render_wgpu::offscreen::OffscreenRenderer;
        let frame = self.frame();
        let (w, h) = self.size();
        let mut renderer = match OffscreenRenderer::new_blocking(w, h, 1) {
            Ok(renderer) => renderer,
            Err(_) => {
                let instance =
                    wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
                let adapter =
                    pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                        power_preference: wgpu::PowerPreference::LowPower,
                        force_fallback_adapter: true,
                        compatible_surface: None,
                        ..Default::default()
                    }))
                    .ok()?;
                let (device, queue) =
                    pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                        .ok()?;
                OffscreenRenderer::from_device_with_adapter(device, queue, &adapter, w, h, 1)
                    .ok()?
            }
        };
        let pixels = renderer.render_rgba(&frame.scene, None).ok()?;
        Screenshot::from_rgba(w, h, pixels)
    }

    pub fn on_node_with_tag(&self, tag: impl Into<String>) -> UiNode<'_> {
        UiNode {
            test: self,
            matcher: NodeMatcher::Tag(tag.into()),
        }
    }

    pub fn on_node_with_text(&self, text: impl Into<String>) -> UiNode<'_> {
        UiNode {
            test: self,
            matcher: NodeMatcher::Text(text.into()),
        }
    }

    /// Nodes whose label or value contains `needle`.
    pub fn on_node_with_text_contains(&self, needle: impl Into<String>) -> UiNode<'_> {
        UiNode {
            test: self,
            matcher: NodeMatcher::TextContains(needle.into()),
        }
    }

    /// Nodes whose label or value starts with `prefix`.
    pub fn on_node_with_text_prefix(&self, prefix: impl Into<String>) -> UiNode<'_> {
        UiNode {
            test: self,
            matcher: NodeMatcher::TextPrefix(prefix.into()),
        }
    }

    pub fn on_node_with_role(&self, role: Role) -> UiNode<'_> {
        UiNode {
            test: self,
            matcher: NodeMatcher::Role(role),
        }
    }

    fn pump_now(&self) {
        let mut content = self.content.borrow_mut();
        let mut inner = self.inner.borrow_mut();
        let inner = &mut *inner;

        animation_driver::tick();

        let scale = inner.runtime.scale;
        let size = inner.size;
        let hover_id = inner.runtime.hover_id;
        let hover_ancestors = inner.runtime.hover_ancestors.clone();
        // Compose through the ambient overlay like the real runtime does, so
        // dialogs, sheets and snackbars land in the frame.
        let overlay = inner.runtime.overlay.clone();
        let mut root = |_: &mut Scheduler| {
            repose_ui::overlay::with_ambient_overlay(overlay.clone(), || {
                let content = (content)();
                overlay.host(Modifier::new().fill_max_size(), content)
            })
        };
        let frame = Rc::new(compose_frame_inner_with_ancestors(
            &mut inner.runtime.sched,
            &mut root,
            scale,
            size,
            hover_id,
            &hover_ancestors,
            &inner.pressed,
            &inner.runtime.textfield_states,
        ));

        inner.runtime.cache_frame(frame.clone());
        inner.runtime.ensure_focused_textfield_state();
        inner.frame = Some(frame);
    }

    fn next_pointer(&self) -> u64 {
        let id = self.next_pointer.get();
        self.next_pointer.set(id + 1);
        id
    }

    fn touch_press(&self, pointer: u64, position: Vec2) {
        let mut inner = self.inner.borrow_mut();
        let result =
            inner
                .runtime
                .handle_touch_press(Some(pointer), position, PointerButton::Primary);
        if let Some(capture) = result.capture_id {
            inner.pressed.insert(capture);
        }
    }

    fn touch_move(&self, pointer: u64, position: Vec2) {
        self.inner
            .borrow_mut()
            .runtime
            .handle_touch_move(Some(pointer), position);
    }

    fn touch_release(&self, pointer: u64, position: Vec2) {
        let mut inner = self.inner.borrow_mut();
        inner
            .runtime
            .handle_touch_release(Some(pointer), position, PointerButton::Primary);
        inner.pressed.clear();
    }

    fn touch_cancel(&self, pointer: u64) {
        let mut inner = self.inner.borrow_mut();
        inner.runtime.handle_touch_cancel(Some(pointer));
        inner.pressed.clear();
    }

    fn dispatch_key(&self, key: Key, modifiers: Modifiers, composed: Option<&str>) {
        let code_point = match &key {
            Key::Character(c) => {
                let cp = *c as u32;
                if cp <= 0xFFFF {
                    cp as u16
                } else {
                    (((cp - 0x10000) >> 10) as u16).wrapping_add(0xD800)
                }
            }
            _ => 0,
        };
        let mut inner = self.inner.borrow_mut();
        let down = KeyEvent {
            key: key.clone(),
            modifiers,
            is_repeat: false,
            event_type: KeyEventType::Down,
            utf16_code_point: u32::from(code_point),
            physical: None,
        };
        inner.runtime.handle_key_with_text(&down, composed);
        let up = KeyEvent {
            event_type: KeyEventType::Up,
            ..down
        };
        inner.runtime.handle_key(&up);
    }

    /// Dispatch a key press (down + up) to the focused node and compose.
    pub fn press_key(&self, key: Key) -> &Self {
        self.dispatch_key(key, Modifiers::default(), None);
        self.pump_now();
        self
    }

    /// Dispatch a press with modifiers (down + up) to the focused node.
    pub fn press_key_with_modifiers(&self, key: Key, modifiers: Modifiers) -> &Self {
        self.dispatch_key(key, modifiers, None);
        self.pump_now();
        self
    }

    /// Type text as per-character key events with composed text, composing
    /// after each character.
    pub fn type_text(&self, text: &str) -> &Self {
        for c in text.chars() {
            let composed = c.to_string();
            self.dispatch_key(Key::Character(c), Modifiers::default(), Some(&composed));
            self.pump_now();
        }
        self
    }

    /// Dispatch a scroll delta at a window-space point and compose.
    /// Move the mouse pointer to `position`, updating hover state, and compose.
    pub fn move_mouse(&self, position: Vec2) {
        let mut inner = self.inner.borrow_mut();
        inner.runtime.handle_pointer_move(position);
        drop(inner);
        self.pump_now();
    }

    pub fn scroll_at(&self, pos: Vec2, delta: Vec2) {
        self.inner
            .borrow_mut()
            .runtime
            .handle_scroll_at(pos, delta, None);
        self.pump_now();
    }

    /// Deterministic swipe between two window-space points in ten steps.
    pub fn swipe_at(&self, from: Vec2, to: Vec2) {
        let pointer = self.next_pointer();
        let mut gesture = repose_app::TouchGestureState::default();
        let scale = self.scale();
        {
            let mut inner = self.inner.borrow_mut();
            gesture.touch_started(&mut inner.runtime, pointer, (from.x, from.y));
            inner.pressed = inner.runtime.pressed_ids.clone();
        }
        for i in 1..=10u32 {
            self.clock.advance(EVENT_INTERVAL);
            let t = i as f32 / 10.0;
            let p = Vec2 {
                x: from.x + (to.x - from.x) * t,
                y: from.y + (to.y - from.y) * t,
            };
            gesture.touch_moved(
                &mut self.inner.borrow_mut().runtime,
                pointer,
                (p.x, p.y),
                scale,
            );
            self.pump_now();
        }
        {
            let mut inner = self.inner.borrow_mut();
            gesture.touch_ended(&mut inner.runtime, pointer, (to.x, to.y), false);
            inner.pressed = inner.runtime.pressed_ids.clone();
        }
        self.pump_now();
    }
}

impl Drop for UiTest {
    fn drop(&mut self) {
        animation_driver::shutdown();
        set_clock(Box::new(SystemClock));
        repose_core::back::set_gesture(false, 0.0);
        let _ = repose_core::back::take_committed();
    }
}

#[derive(Clone)]
enum NodeMatcher {
    Tag(String),
    Text(String),
    TextContains(String),
    TextPrefix(String),
    Role(Role),
    DescendantOf(Box<NodeMatcher>, Box<NodeMatcher>),
    AncestorOf(Box<NodeMatcher>, Box<NodeMatcher>),
    ClickableAncestorOf(Box<NodeMatcher>),
}

struct MatchCtx<'a> {
    frame: &'a Frame,
    by_id: std::collections::HashMap<u64, usize>,
    clickable: HashSet<u64>,
}

impl MatchCtx<'_> {
    fn has_ancestor_matching(&self, node: &SemNode, matcher: &NodeMatcher) -> bool {
        let mut cur = node.parent;
        while let Some(pid) = cur {
            let Some(&idx) = self.by_id.get(&pid) else {
                return false;
            };
            let parent = &self.frame.semantics_nodes[idx];
            if matcher.matches(parent, self) {
                return true;
            }
            cur = parent.parent;
        }
        false
    }

    fn is_ancestor_of_matching(
        &self,
        node: &SemNode,
        matcher: &NodeMatcher,
        include_self: bool,
    ) -> bool {
        self.frame.semantics_nodes.iter().any(|other| {
            if !matcher.matches(other, self) {
                return false;
            }
            let mut cur = if include_self {
                Some(other.id)
            } else {
                other.parent
            };
            while let Some(id) = cur {
                if id == node.id {
                    return true;
                }
                cur = self
                    .by_id
                    .get(&id)
                    .and_then(|&i| self.frame.semantics_nodes[i].parent);
            }
            false
        })
    }
}

impl NodeMatcher {
    fn matches(&self, node: &SemNode, ctx: &MatchCtx<'_>) -> bool {
        match self {
            NodeMatcher::Tag(tag) => node.test_tag.as_deref() == Some(tag.as_str()),
            NodeMatcher::Text(text) => {
                node.label.as_deref() == Some(text.as_str())
                    || node.value.as_deref() == Some(text.as_str())
            }
            NodeMatcher::TextContains(needle) => {
                node.label
                    .as_deref()
                    .is_some_and(|l| l.contains(needle.as_str()))
                    || node
                        .value
                        .as_deref()
                        .is_some_and(|v| v.contains(needle.as_str()))
            }
            NodeMatcher::TextPrefix(prefix) => {
                node.label
                    .as_deref()
                    .is_some_and(|l| l.starts_with(prefix.as_str()))
                    || node
                        .value
                        .as_deref()
                        .is_some_and(|v| v.starts_with(prefix.as_str()))
            }
            NodeMatcher::Role(role) => node.role == *role,
            NodeMatcher::DescendantOf(inner, ancestor) => {
                inner.matches(node, ctx) && ctx.has_ancestor_matching(node, ancestor)
            }
            NodeMatcher::AncestorOf(inner, descendant) => {
                inner.matches(node, ctx) && ctx.is_ancestor_of_matching(node, descendant, false)
            }
            NodeMatcher::ClickableAncestorOf(descendant) => {
                ctx.clickable.contains(&node.id)
                    && ctx.is_ancestor_of_matching(node, descendant, true)
            }
        }
    }

    fn describe(&self) -> String {
        match self {
            NodeMatcher::Tag(tag) => format!("testTag={tag:?}"),
            NodeMatcher::Text(text) => format!("text={text:?}"),
            NodeMatcher::TextContains(needle) => format!("textContains={needle:?}"),
            NodeMatcher::TextPrefix(prefix) => format!("textPrefix={prefix:?}"),
            NodeMatcher::Role(role) => format!("role={role:?}"),
            NodeMatcher::DescendantOf(inner, ancestor) => {
                format!("{} descendantOf {}", inner.describe(), ancestor.describe())
            }
            NodeMatcher::AncestorOf(inner, descendant) => {
                format!("{} ancestorOf {}", inner.describe(), descendant.describe())
            }
            NodeMatcher::ClickableAncestorOf(descendant) => {
                format!("clickableAncestorOf {}", descendant.describe())
            }
        }
    }
}

/// A lazy handle to one semantics node in the latest frame.
///
/// Every method re-resolves the matcher against the current frame, so the
/// handle stays valid across recompositions.
pub struct UiNode<'a> {
    test: &'a UiTest,
    matcher: NodeMatcher,
}

impl<'a> UiNode<'a> {
    fn all(&self) -> Vec<SemNode> {
        let frame = self.test.frame();
        let mut by_id: std::collections::HashMap<u64, usize> = std::collections::HashMap::new();
        for (i, n) in frame.semantics_nodes.iter().enumerate() {
            by_id.insert(n.id, i);
        }
        let clickable: HashSet<u64> = frame
            .hit_regions
            .iter()
            .filter(|h| h.on_click.is_some())
            .map(|h| h.id)
            .collect();
        let ctx = MatchCtx {
            frame: &frame,
            by_id,
            clickable,
        };
        frame
            .semantics_nodes
            .iter()
            .filter(|node| self.matcher.matches(node, &ctx))
            .cloned()
            .collect()
    }

    fn one(&self) -> SemNode {
        let mut nodes = self.all();
        match nodes.len() {
            1 => nodes.remove(0),
            0 => panic!(
                "no node found for {}\n{}",
                self.matcher.describe(),
                self.test.dump_semantics_tree()
            ),
            count => panic!(
                "expected one node for {} but found {count}\n{}",
                self.matcher.describe(),
                self.test.dump_semantics_tree()
            ),
        }
    }

    /// All matching nodes in the latest frame (possibly empty).
    pub fn fetch_all(&self) -> Vec<SemNode> {
        self.all()
    }

    pub fn assert_count(&self, expected: usize) -> &Self {
        let count = self.all().len();
        assert_eq!(
            count,
            expected,
            "expected {expected} nodes for {}\n{}",
            self.matcher.describe(),
            self.test.dump_semantics_tree()
        );
        self
    }

    /// Narrow to nodes matching this matcher that are descendants of a node
    /// matching `ancestor`.
    pub fn descendant_of(self, ancestor: &UiNode<'a>) -> UiNode<'a> {
        UiNode {
            test: self.test,
            matcher: NodeMatcher::DescendantOf(
                Box::new(self.matcher),
                Box::new(ancestor.matcher.clone()),
            ),
        }
    }

    /// Narrow to nodes matching this matcher that are ancestors of a node
    /// matching `descendant`.
    pub fn ancestor_of(self, descendant: &UiNode<'a>) -> UiNode<'a> {
        UiNode {
            test: self.test,
            matcher: NodeMatcher::AncestorOf(
                Box::new(self.matcher),
                Box::new(descendant.matcher.clone()),
            ),
        }
    }

    /// The nearest clickable ancestor-or-self of `descendant`'s node (for
    /// example the button wrapping a text label). Resolves through
    /// [`fetch_all`](Self::fetch_all) when several clickables nest.
    pub fn clickable_ancestor_of(descendant: &UiNode<'a>) -> UiNode<'a> {
        UiNode {
            test: descendant.test,
            matcher: NodeMatcher::ClickableAncestorOf(Box::new(descendant.matcher.clone())),
        }
    }

    /// Press at this node's centre, swipe to a node-local point in ten
    /// deterministic steps, release, and compose.
    pub fn perform_swipe(&self, to_local: Vec2) -> &Self {
        self.perform_touch_input(|touch| {
            touch.down_center();
            let delta = to_local - touch.center();
            touch.move_by_steps(delta, 10);
            touch.pump();
            touch.up();
        });
        self
    }

    /// Press at this node's centre, hold for 500ms of simulated time,
    /// release, and compose.
    pub fn perform_long_press(&self) -> &Self {
        self.perform_touch_input(|touch| {
            touch.down_center();
            touch.test().advance_time_by(Duration::from_millis(500));
            touch.up();
        });
        self
    }

    /// Window-space rect. Uses the hit region when the tagged node creates
    /// one, so transforms and clipping are included.
    pub fn bounds_in_window(&self) -> Rect {
        let node = self.one();
        if let NodeMatcher::Tag(tag) = &self.matcher
            && let Some(hit) = self
                .test
                .frame()
                .hit_regions
                .iter()
                .find(|hit| hit.test_tag.as_deref() == Some(tag.as_str()))
        {
            return hit.rect;
        }
        node.rect
    }

    /// Window-space origin, before clipping. Falls back to the semantics rect.
    pub fn origin_in_window(&self) -> Vec2 {
        let node = self.one();
        if let NodeMatcher::Tag(tag) = &self.matcher
            && let Some(hit) = self
                .test
                .frame()
                .hit_regions
                .iter()
                .find(|hit| hit.test_tag.as_deref() == Some(tag.as_str()))
        {
            return hit_region_transformed_origin(hit);
        }
        Vec2 {
            x: node.rect.x,
            y: node.rect.y,
        }
    }

    pub fn text(&self) -> Option<String> {
        let node = self.one();
        node.label.or(node.value)
    }

    pub fn assert_exists(&self) -> &Self {
        self.one();
        self
    }

    pub fn assert_does_not_exist(&self) -> &Self {
        let nodes = self.all();
        assert!(
            nodes.is_empty(),
            "expected no node for {} but found {}",
            self.matcher.describe(),
            nodes.len()
        );
        self
    }

    fn is_displayed(&self) -> bool {
        let node = self.one();
        let (width, height) = self.test.size();
        let viewport = Rect {
            x: 0.0,
            y: 0.0,
            w: width as f32,
            h: height as f32,
        };
        let rect = self.bounds_in_window();
        !node.hidden && rect.w > 0.0 && rect.h > 0.0 && intersects(rect, viewport)
    }

    pub fn assert_is_displayed(&self) -> &Self {
        assert!(
            self.is_displayed(),
            "node {} is not displayed\n{}",
            self.matcher.describe(),
            self.test.dump_semantics_tree()
        );
        self
    }

    /// Swipe the viewport until this node intersects it (bounded), then
    /// assert it is displayed.
    pub fn scroll_into_view(&self) -> &Self {
        let (vw, vh) = self.test.size();
        let viewport = Rect {
            x: 0.0,
            y: 0.0,
            w: vw as f32,
            h: vh as f32,
        };
        let center = Vec2 {
            x: vw as f32 / 2.0,
            y: vh as f32 / 2.0,
        };
        for _ in 0..80 {
            let nodes = self.fetch_all();
            let dy = match nodes.first() {
                Some(node) if nodes.len() == 1 => {
                    let rect = self.bounds_in_window();
                    if !node.hidden && intersects(rect, viewport) {
                        return self;
                    }
                    if rect.y + rect.h <= 0.0 {
                        -(vh as f32) * 0.8
                    } else if rect.y >= vh as f32 {
                        vh as f32 * 0.8
                    } else {
                        return self;
                    }
                }
                _ => vh as f32 * 0.8,
            };
            self.test.scroll_at(center, Vec2 { x: 0.0, y: dy });
        }
        self.assert_is_displayed();
        self
    }

    pub fn assert_text_equals(&self, expected: &str) -> &Self {
        let text = self.text();
        assert_eq!(
            text.as_deref(),
            Some(expected),
            "text mismatch for {}",
            self.matcher.describe()
        );
        self
    }

    pub fn assert_is_enabled(&self) -> &Self {
        let node = self.one();
        assert!(node.enabled, "node {} is disabled", self.matcher.describe());
        self
    }

    /// Dispatch a tap at the node's visible centre and compose the result.
    pub fn perform_click(&self) -> &Self {
        let rect = self.bounds_in_window();
        assert!(
            rect.w > 0.0 && rect.h > 0.0,
            "node {} has no clickable area",
            self.matcher.describe()
        );
        let position = Vec2 {
            x: rect.x + rect.w / 2.0,
            y: rect.y + rect.h / 2.0,
        };
        let path = hit_test_frame_path(&self.test.frame(), position);
        assert!(
            !path.is_empty(),
            "node {} is not hit-testable at {position:?}",
            self.matcher.describe()
        );

        let pointer = self.test.next_pointer();
        self.test.touch_press(pointer, position);
        self.test.touch_release(pointer, position);
        self.test.pump();
        self
    }

    /// Inject touch events in node-local coordinates. Event time advances by
    /// one frame per move, so drag velocity is deterministic.
    pub fn perform_touch_input(&self, block: impl FnOnce(&mut TouchInput<'_>)) -> &Self {
        let _node = self.one();
        let rect = self.bounds_in_window();
        let pointer = self.test.next_pointer();
        let mut input = TouchInput {
            test: self.test,
            origin: Vec2 {
                x: rect.x,
                y: rect.y,
            },
            size: Vec2 {
                x: rect.w,
                y: rect.h,
            },
            position: Vec2::default(),
            pointer,
            down: false,
        };
        block(&mut input);
        self.test.pump();
        self
    }
}

/// Touch driver handed to [`UiNode::perform_touch_input`].
///
/// Coordinates are local to the node; `(0, 0)` is its top-left and
/// [`center`](Self::center) is its centre. A move advances the clock by one
/// frame before dispatch.
pub struct TouchInput<'a> {
    test: &'a UiTest,
    origin: Vec2,
    size: Vec2,
    position: Vec2,
    pointer: u64,
    down: bool,
}

impl TouchInput<'_> {
    pub fn center(&self) -> Vec2 {
        Vec2 {
            x: self.size.x / 2.0,
            y: self.size.y / 2.0,
        }
    }

    pub fn down_center(&mut self) {
        let center = self.center();
        self.down_at(center);
    }

    pub fn down_at(&mut self, position: Vec2) {
        assert!(!self.down, "touch is already down");
        self.down = true;
        self.position = position;
        self.test.touch_press(self.pointer, self.world(position));
    }

    pub fn move_to(&mut self, position: Vec2) {
        assert!(self.down, "move_to called while touch is up");
        self.test.clock.advance(EVENT_INTERVAL);
        self.position = position;
        self.test.touch_move(self.pointer, self.world(position));
    }

    pub fn move_by(&mut self, delta: Vec2) {
        let next = self.position + delta;
        self.move_to(next);
    }

    pub fn move_by_steps(&mut self, delta: Vec2, steps: u32) {
        assert!(steps > 0, "move_by_steps needs at least one step");
        let step = Vec2 {
            x: delta.x / steps as f32,
            y: delta.y / steps as f32,
        };
        for _ in 0..steps {
            self.move_by(step);
        }
    }

    pub fn up(&mut self) {
        assert!(self.down, "up called while touch is up");
        self.down = false;
        self.test
            .touch_release(self.pointer, self.world(self.position));
    }

    pub fn cancel(&mut self) {
        assert!(self.down, "cancel called while touch is up");
        self.down = false;
        self.test.touch_cancel(self.pointer);
    }

    /// Compose the current UI mid-gesture.
    pub fn pump(&self) {
        self.test.pump();
    }

    pub fn advance(&self, duration: Duration) {
        self.test.clock.advance(duration);
    }

    pub fn test(&self) -> &UiTest {
        self.test
    }

    fn world(&self, position: Vec2) -> Vec2 {
        self.origin + position
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccessibilityIssueKind {
    NoName,
    SameName,
    SmallTarget,
    OutOfOrder,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessibilityIssue {
    pub kind: AccessibilityIssueKind,
    pub node_id: u64,
    pub detail: String,
}

fn spoken_name(
    nodes: &[SemNode],
    by_id: &std::collections::HashMap<u64, usize>,
    idx: usize,
) -> String {
    let node = &nodes[idx];
    for candidate in [&node.label, &node.value, &node.state_description] {
        if let Some(text) = candidate {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    let mut parts: Vec<&str> = Vec::new();
    for other in nodes.iter() {
        let mut cur = other.parent;
        let mut descends = false;
        while let Some(pid) = cur {
            if pid == node.id {
                descends = true;
                break;
            }
            cur = by_id.get(&pid).and_then(|&i| nodes[i].parent);
        }
        if descends {
            if let Some(text) = other.label.as_deref().or(other.value.as_deref()) {
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    parts.push(trimmed);
                }
            }
        }
    }
    parts.join(" ")
}

/// Hash of a frame's scene graph, for comparing frames captured by
/// [`UiTest::advance_frames`] without keeping every scene alive.
pub fn scene_fingerprint(frame: &Frame) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    format!("{:?}", frame.scene).hash(&mut hasher);
    hasher.finish()
}

/// Raw RGBA8 pixels captured from a renderer (the headless harness has no
/// GPU readback, so hosts supply these). Helpers mirror the tolerance
/// pattern the reference framework uses for golden comparisons.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Screenshot {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScreenshotDiff {
    pub differing_bytes: usize,
    pub total_bytes: usize,
    pub max_delta: u8,
    pub first: Option<(u32, u32)>,
}

impl Screenshot {
    pub fn from_rgba(width: u32, height: u32, pixels: Vec<u8>) -> Option<Self> {
        if pixels.len() == (width as usize) * (height as usize) * 4 {
            Some(Self {
                width,
                height,
                pixels,
            })
        } else {
            None
        }
    }

    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let i = ((y * self.width + x) * 4) as usize;
        Some([
            self.pixels[i],
            self.pixels[i + 1],
            self.pixels[i + 2],
            self.pixels[i + 3],
        ])
    }

    pub fn crop(&self, x: u32, y: u32, width: u32, height: u32) -> Option<Screenshot> {
        if x.checked_add(width)? > self.width || y.checked_add(height)? > self.height {
            return None;
        }
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for row in y..y + height {
            let start = ((row * self.width + x) * 4) as usize;
            pixels.extend_from_slice(&self.pixels[start..start + (width * 4) as usize]);
        }
        Screenshot::from_rgba(width, height, pixels)
    }

    pub fn diff_stats(&self, other: &Screenshot) -> Option<ScreenshotDiff> {
        if self.width != other.width || self.height != other.height {
            return None;
        }
        let mut diff = ScreenshotDiff {
            differing_bytes: 0,
            total_bytes: self.pixels.len(),
            max_delta: 0,
            first: None,
        };
        for (i, (a, b)) in self.pixels.iter().zip(&other.pixels).enumerate() {
            let delta = a.abs_diff(*b);
            if delta > 0 {
                diff.differing_bytes += 1;
                diff.max_delta = diff.max_delta.max(delta);
                if diff.first.is_none() {
                    let px = (i / 4) as u32;
                    diff.first = Some((px % self.width, px / self.width));
                }
            }
        }
        Some(diff)
    }

    pub fn changed_pixel_count(&self, other: &Screenshot) -> Option<usize> {
        let diff = self.diff_stats(other)?;
        if diff.max_delta == 0 {
            return Some(0);
        }
        let mut count = 0usize;
        for px in self
            .pixels
            .chunks_exact(4)
            .zip(other.pixels.chunks_exact(4))
        {
            if px.0 != px.1 {
                count += 1;
            }
        }
        Some(count)
    }

    /// Golden comparison: passes when no byte differs by more than 2, or at
    /// most 1% of bytes differ at all.
    pub fn matches_golden(&self, golden: &Screenshot) -> bool {
        let Some(diff) = self.diff_stats(golden) else {
            return false;
        };
        diff.max_delta <= 2 || diff.differing_bytes * 100 <= diff.total_bytes
    }
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn parse_script_key(name: &str) -> Option<Key> {
    if let Some(rest) = name.strip_prefix("char:") {
        let mut chars = rest.chars();
        return match (chars.next(), chars.next()) {
            (Some(c), None) => Some(Key::Character(c)),
            _ => None,
        };
    }
    Some(match name {
        "Enter" => Key::Enter,
        "Escape" => Key::Escape,
        "Tab" => Key::Tab,
        "Backspace" => Key::Backspace,
        "Delete" => Key::Delete,
        "Insert" => Key::Insert,
        "Home" => Key::Home,
        "End" => Key::End,
        "PageUp" => Key::PageUp,
        "PageDown" => Key::PageDown,
        "ArrowLeft" => Key::ArrowLeft,
        "ArrowRight" => Key::ArrowRight,
        "ArrowUp" => Key::ArrowUp,
        "ArrowDown" => Key::ArrowDown,
        "Space" => Key::Character(' '),
        single if single.chars().count() == 1 => Key::Character(single.chars().next().unwrap()),
        _ => return None,
    })
}

fn intersects(a: Rect, b: Rect) -> bool {
    let left = a.x.max(b.x);
    let top = a.y.max(b.y);
    let right = (a.x + a.w).min(b.x + b.w);
    let bottom = (a.y + a.h).min(b.y + b.h);
    right > left && bottom > top
}
