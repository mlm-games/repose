//! Material 3 Ripple indication.
//!
//! Animation specs matching Compose `RippleAnimation`:
//!   - Fade in:  alpha 0->1, 75ms, LinearEasing
//!   - Expand:   radius 0.3·maxDim -> targetRadius, 225ms, FastOutSlowInEasing
//!   - Center:   pressPos -> layoutCenter, 225ms, LinearEasing (bounded only)
//!   - Fade out: alpha 1->0, 150ms, LinearEasing (after fade-in completes)
//!
//! Compose's RippleAnimation.always completes fade-in to 1.0 before fading out,
//! even if the press was released before fade-in finished.
//! See RippleAnimation.kt `if (finishRequested && !finishedFadingIn) alpha = 1f`.

use std::cell::RefCell;
use std::rc::Rc;
use web_time::Duration;

use repose_core::animation::{AnimatedValue, AnimationSpec, Easing};
use repose_core::animation_driver;
use repose_core::{
    Color, Dp, Indication, IndicationDrawNode, IndicationNodeFactory, InteractionSource, PressId,
    Px, Rect, Scene, SceneNode, Vec2, remember_state_with_key, remember_with_key, request_frame,
};

const FADE_IN_MS: u64 = 75;
const RADIUS_MS: u64 = 225;
const FADE_OUT_MS: u64 = 150;

/// StateTokens.PressedStateLayerOpacity -> fixed press opacity multiplier matching Compose.
const PRESS_ALPHA: f32 = 0.10;
/// StateTokens.FocusStateLayerOpacity -> Material 3 focus state layer opacity.
const FOCUS_ALPHA: f32 = 0.10;
/// StateTokens.HoverStateLayerOpacity -> Material 3 hover state layer opacity.
const HOVER_ALPHA: f32 = 0.08;
const DRAG_ALPHA: f32 = 0.16;

const HOVER_TRANSITION_MS: u64 = 15;

/// Inset focus ring drawn instead of the focus state layer
/// (Compose `RippleThemeConfiguration.Focus.InsetRing`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FocusRing {
    pub outer_inset: Dp,
    pub outer_width: Dp,
    pub outer_color: Color,
    pub inner_inset: Dp,
    pub inner_width: Dp,
    pub inner_color: Color,
}

impl FocusRing {
    /// Compose's `InsetFocusRingThemeConfiguration` geometry (outer 0/2dp,
    /// inner 1/3dp) with the given stroke colors.
    pub fn inset(outer_color: Color, inner_color: Color) -> Self {
        Self {
            outer_inset: Dp::ZERO,
            outer_width: Dp(2.0),
            outer_color,
            inner_inset: Dp(1.0),
            inner_width: Dp(3.0),
            inner_color,
        }
    }
}

thread_local! {
    static FOCUS_RING: std::cell::RefCell<Option<FocusRing>> =
        const { std::cell::RefCell::new(None) };
}

/// Provide the inset focus ring for the ripples composed inside `f`
/// (Compose `LocalRippleThemeConfiguration` with `Focus.InsetRing`).
pub fn with_focus_ring<R>(ring: Option<FocusRing>, f: impl FnOnce() -> R) -> R {
    struct Guard(Option<FocusRing>);
    impl Drop for Guard {
        fn drop(&mut self) {
            let previous = self.0.take();
            FOCUS_RING.with(|slot| *slot.borrow_mut() = previous);
        }
    }
    let previous = FOCUS_RING.with(|slot| slot.replace(ring));
    let _guard = Guard(previous);
    f()
}

fn focus_ring() -> Option<FocusRing> {
    FOCUS_RING.with(|slot| *slot.borrow())
}

#[derive(Clone, Debug)]
pub struct RippleConfig {
    pub bounded: bool,
    /// Fixed ripple radius in [`Dp`]. `None` = derive from layout size.
    pub radius: Option<Dp>,
    pub color: Option<Color>,
    pub enable_press: bool,
    pub enable_focus: bool,
    pub enable_hover: bool,
    pub enable_drag: bool,
    pub press_offset: Option<Vec2>,
    /// Global alpha multiplier.
    pub alpha_scale: f32,
    /// Per-state alpha overrides (Compose `RippleAlpha`).
    pub pressed_alpha: Option<f32>,
    pub focused_alpha: Option<f32>,
    pub dragged_alpha: Option<f32>,
    pub hovered_alpha: Option<f32>,
    /// Inset focus ring, when the theme asks for one.
    pub focus_ring: Option<FocusRing>,
}

impl Default for RippleConfig {
    fn default() -> Self {
        Self {
            bounded: true,
            radius: None,
            color: None,
            enable_press: true,
            enable_focus: true,
            enable_hover: true,
            enable_drag: true,
            press_offset: None,
            alpha_scale: 1.0,
            pressed_alpha: None,
            focused_alpha: None,
            dragged_alpha: None,
            hovered_alpha: None,
            focus_ring: None,
        }
    }
}

pub fn ripple(config: RippleConfig) -> Rc<dyn IndicationNodeFactory> {
    // `LocalRippleConfiguration` is a composition local: draw runs outside the
    // composition locals stack, so it must be resolved where the ripple is
    // attached. Precedence is Compose's: explicit color, then the
    // configuration's, then content color.
    Rc::new(RippleNodeFactory {
        config: resolve_locals(config),
        resolve_locals: false,
    })
}

fn resolve_locals(mut config: RippleConfig) -> RippleConfig {
    let cfg = repose_core::locals::ripple_configuration();
    if !cfg.enabled {
        config.enable_press = false;
        config.enable_focus = false;
        config.enable_hover = false;
        config.enable_drag = false;
    }
    if config.color.is_none() {
        config.color = cfg
            .color
            .or_else(|| Some(repose_core::locals::content_color()));
    }
    if config.focus_ring.is_none() {
        config.focus_ring = focus_ring();
    }
    if let Some(overrides) = cfg.ripple_alpha {
        config.pressed_alpha = overrides.pressed_alpha.or(config.pressed_alpha);
        config.focused_alpha = overrides.focused_alpha.or(config.focused_alpha);
        config.dragged_alpha = overrides.dragged_alpha.or(config.dragged_alpha);
        config.hovered_alpha = overrides.hovered_alpha.or(config.hovered_alpha);
    }
    config
}

/// Default factory for `LocalIndication`. Deliberately unresolved: the
/// theme root installs it once, and `Modifier::clickable` asks it to resolve
/// against the locals of the subtree that actually uses it.
pub fn default_ripple() -> Rc<dyn IndicationNodeFactory> {
    Rc::new(RippleNodeFactory {
        config: RippleConfig::default(),
        resolve_locals: true,
    })
}

#[derive(Clone, Debug)]
pub struct RippleNodeFactory {
    pub config: RippleConfig,
    /// Whether the factory still has to read `LocalRippleConfiguration`.
    pub resolve_locals: bool,
}

impl Indication for RippleNodeFactory {}

impl IndicationNodeFactory for RippleNodeFactory {
    fn create(
        &self,
        interaction_source: &InteractionSource,
        view_id: u64,
    ) -> Box<dyn IndicationDrawNode> {
        Box::new(RippleDrawNode::new(
            interaction_source.clone(),
            self.config.clone(),
            view_id,
        ))
    }

    fn resolve_in_composition(&self) -> Option<Rc<dyn IndicationNodeFactory>> {
        if !self.resolve_locals {
            return None;
        }
        Some(Rc::new(RippleNodeFactory {
            config: resolve_locals(self.config.clone()),
            resolve_locals: false,
        }))
    }
}

struct RippleState {
    press_id: PressId,
    origin: Vec2,
    phase: u8,
    release_pending: bool,
    slot: u64,
    alpha_anim: Rc<RefCell<AnimatedValue<f32>>>,
    rad_anim: Rc<RefCell<AnimatedValue<f32>>>,
    ctr_anim: Rc<RefCell<AnimatedValue<f32>>>,
}

#[derive(Default)]
struct RipplePool {
    ripples: Vec<RippleState>,
    seen_ids: std::collections::HashSet<PressId>,
    next_slot: u64,
    seeded: bool,
}

struct RippleDrawNode {
    interaction_source: InteractionSource,
    config: RippleConfig,
    view_id: u64,
}

impl RippleDrawNode {
    fn new(interaction_source: InteractionSource, config: RippleConfig, view_id: u64) -> Self {
        Self {
            interaction_source,
            config,
            view_id,
        }
    }

    fn anim_base(&self) -> String {
        format!(
            "rp:{}:{:p}",
            self.view_id,
            self.interaction_source.stable_id()
        )
    }

    fn register_driver(key: &str, anim: Rc<RefCell<AnimatedValue<f32>>>) {
        animation_driver::register_tracked(
            key.to_string(),
            Rc::new(RefCell::new(move || anim.borrow_mut().update())),
        );
        request_frame();
    }
}

impl IndicationDrawNode for RippleDrawNode {
    fn draw(&self, scene: &mut Scene, rect: Rect, radius: [Px; 4], alpha: f32) {
        let base_color = self
            .config
            .color
            .unwrap_or_else(repose_core::locals::content_color);

        let bounded = self.config.bounded;
        let base = self.anim_base();

        let center_scene = Vec2 {
            x: rect.x + rect.w * 0.5,
            y: rect.y + rect.h * 0.5,
        };
        let target_radius = self.config.radius.map(|r| r.to_px().0).unwrap_or_else(|| {
            let diag = (rect.w * rect.w + rect.h * rect.h).sqrt();
            if bounded {
                diag * 0.5 + Dp(10.0).to_px().0
            } else {
                diag * 0.5
            }
        });

        let enable_hover = self.config.enable_hover;
        // Compose only focusables in non-touch mode (`focusableInNonTouchMode`),
        // so a pointer click never draws a focus layer.
        let enable_focus =
            self.config.enable_focus && self.interaction_source.collect_is_focus_visible();
        let enable_drag = self.config.enable_drag;
        let alpha_scale = self.config.alpha_scale.clamp(0.0, 1.0);
        let latest = self
            .interaction_source
            .collect_latest_filtered(|i| match i {
                repose_core::ActiveInteraction::Hover => enable_hover,
                repose_core::ActiveInteraction::Focus => enable_focus,
                repose_core::ActiveInteraction::Drag => enable_drag,
                _ => false,
            });
        let target_layer_alpha = match latest {
            Some(repose_core::ActiveInteraction::Hover) => {
                self.config.hovered_alpha.unwrap_or(HOVER_ALPHA) * alpha_scale
            }
            Some(repose_core::ActiveInteraction::Focus) => {
                self.config.focused_alpha.unwrap_or(FOCUS_ALPHA) * alpha_scale
            }
            Some(repose_core::ActiveInteraction::Drag) => {
                self.config.dragged_alpha.unwrap_or(DRAG_ALPHA) * alpha_scale
            }
            _ => 0.0,
        };

        let k_layer_alpha = format!("{}:la", base);
        let k_layer_target = format!("{}:lat", base);
        let layer_driver_key = format!("{}:drv:la", base);
        let layer_alpha = remember_state_with_key(&k_layer_alpha, || {
            AnimatedValue::new(
                0.0f32,
                AnimationSpec::tween(Duration::from_millis(HOVER_TRANSITION_MS), Easing::Linear),
            )
        });
        let layer_target = remember_state_with_key(&k_layer_target, || 0.0f32);
        animation_driver::touch(&layer_driver_key);
        let current_target = *layer_target.borrow();
        if (current_target - target_layer_alpha).abs() > 1e-6 {
            *layer_target.borrow_mut() = target_layer_alpha;
            let duration = match latest {
                Some(repose_core::ActiveInteraction::Focus)
                | Some(repose_core::ActiveInteraction::Drag) => 45,
                None if (current_target - DRAG_ALPHA * alpha_scale).abs() < 1e-6 => 150,
                _ => HOVER_TRANSITION_MS,
            };
            let spec = AnimationSpec::tween(Duration::from_millis(duration), Easing::Linear);
            {
                let mut a = layer_alpha.borrow_mut();
                a.set_spec(spec);
                a.set_target(target_layer_alpha);
            }
            Self::register_driver(&layer_driver_key, layer_alpha.clone());
        }
        let layer_a = *layer_alpha.borrow().get() * alpha;
        // The inset ring has its own focus-driven animation: it must stay
        // while focused, even when another interaction (hover) is the latest.
        let is_focused = self.interaction_source.collect_is_focus_visible();
        let ring_a = {
            let key = format!("{}:ra", base);
            let anim = remember_state_with_key(&key, || {
                AnimatedValue::new(
                    0.0f32,
                    AnimationSpec::tween(Duration::from_millis(45), Easing::Linear),
                )
            });
            anim.borrow_mut()
                .set_target(if is_focused { 1.0 } else { 0.0 });
            if anim.borrow_mut().update() {
                request_frame();
            }
            *anim.borrow().get()
        };
        if layer_a > 0.001 {
            if let Some(ring) = self.config.focus_ring
                && ring_a > 0.001
            {
                let ring_node = |scene: &mut Scene, inset: Dp, width: Dp, color: Color| {
                    if width.0 <= 0.0 {
                        return;
                    }
                    let inset_px = inset.to_px().0;
                    scene.nodes.push(SceneNode::Border {
                        rect: Rect {
                            x: rect.x + inset_px,
                            y: rect.y + inset_px,
                            w: (rect.w - inset_px * 2.0).max(0.0),
                            h: (rect.h - inset_px * 2.0).max(0.0),
                        },
                        brush: repose_core::Brush::Solid(color),
                        width: width.to_px(),
                        radius: radius.map(|r| Px((r.0 - inset_px).max(0.0))),
                        dash: None,
                    });
                };
                ring_node(
                    scene,
                    ring.outer_inset,
                    Dp(ring.outer_width.0 * ring_a),
                    ring.outer_color.with_alpha_f32(ring_a),
                );
                ring_node(
                    scene,
                    ring.inner_inset,
                    Dp(ring.inner_width.0 * ring_a),
                    ring.inner_color.with_alpha_f32(ring_a),
                );
            } else {
                let brush = base_color.with_alpha_f32(layer_a).into();
                if bounded {
                    scene.nodes.push(SceneNode::PushClip {
                        rect,
                        radius,
                        op: repose_core::ClipOp::Intersect,
                    });
                }
                scene.nodes.push(SceneNode::Ellipse {
                    rect: Rect {
                        x: center_scene.x - target_radius,
                        y: center_scene.y - target_radius,
                        w: target_radius * 2.0,
                        h: target_radius * 2.0,
                    },
                    brush,
                });
                if bounded {
                    scene.nodes.push(SceneNode::PopClip);
                }
            }
        }

        if !self.config.enable_press {
            return;
        }

        let start_radius = rect.w.max(rect.h) * 0.3;

        let active = self.interaction_source.collect_active_presses();
        let last_pid = self.interaction_source.collect_last_press_id();
        let last_pos = self.interaction_source.collect_last_press_position();

        let k_pool = format!("{}:pool", base);
        let pool_cell = remember_with_key(&k_pool, || RefCell::new(RipplePool::default()));
        let mut pool = pool_cell.borrow_mut();

        if !pool.seeded {
            pool.seeded = true;
            for (id, _) in &active {
                pool.seen_ids.insert(*id);
            }
            if let Some(id) = last_pid {
                pool.seen_ids.insert(id);
            }
        }

        let ripple_ids: Vec<_> = pool.ripples.iter().map(|r| r.press_id).collect();
        pool.seen_ids.retain(|id| {
            active.iter().any(|(a, _)| a == id)
                || ripple_ids.iter().any(|r| r == id)
                || Some(*id) == last_pid
        });

        let mut new_ripples: Vec<(PressId, Vec2, bool)> = Vec::new();
        for (id, pos) in &active {
            if !pool.seen_ids.contains(id) && !pool.ripples.iter().any(|r| r.press_id == *id) {
                new_ripples.push((*id, *pos, false));
            }
        }
        if let Some(id) = last_pid
            && !pool.seen_ids.contains(&id)
            && !pool.ripples.iter().any(|r| r.press_id == id)
            && let Some(pos) = last_pos
        {
            new_ripples.push((id, pos, true));
        }

        if !new_ripples.is_empty() {
            for r in pool.ripples.iter_mut() {
                r.release_pending = true;
            }
        }
        for (id, pos, released) in new_ripples {
            if pool.ripples.len() >= 16 || pool.seen_ids.contains(&id) {
                continue;
            }
            pool.seen_ids.insert(id);
            let slot = pool.next_slot;
            pool.next_slot += 1;
            let mk = |dur: u64, easing: Easing| {
                let anim = Rc::new(RefCell::new(AnimatedValue::new(
                    0.0f32,
                    AnimationSpec::tween(Duration::from_millis(dur), easing),
                )));
                anim.borrow_mut().set_target(1.0);
                anim
            };
            let alpha_anim = mk(FADE_IN_MS, Easing::Linear);
            let rad_anim = mk(RADIUS_MS, Easing::FastOutSlowIn);
            let ctr_anim = mk(RADIUS_MS, Easing::Linear);
            Self::register_driver(&format!("{base}:s{slot}:drv:a"), alpha_anim.clone());
            Self::register_driver(&format!("{base}:s{slot}:drv:r"), rad_anim.clone());
            Self::register_driver(&format!("{base}:s{slot}:drv:c"), ctr_anim.clone());
            pool.ripples.push(RippleState {
                press_id: id,
                origin: pos,
                phase: 1,
                release_pending: released,
                slot,
                alpha_anim,
                rad_anim,
                ctr_anim,
            });
        }

        for r in pool.ripples.iter_mut() {
            if !active.iter().any(|(id, _)| *id == r.press_id) {
                r.release_pending = true;
            }
        }

        let mut idx = 0;
        while idx < pool.ripples.len() {
            let slot = pool.ripples[idx].slot;
            animation_driver::touch(&format!("{base}:s{slot}:drv:a"));
            animation_driver::touch(&format!("{base}:s{slot}:drv:r"));
            animation_driver::touch(&format!("{base}:s{slot}:drv:c"));

            let (phase, release_pending, fade_pct, rad_pct, ctr_pct) = {
                let r = &pool.ripples[idx];
                (
                    r.phase,
                    r.release_pending,
                    *r.alpha_anim.borrow().get(),
                    *r.rad_anim.borrow().get(),
                    *r.ctr_anim.borrow().get(),
                )
            };

            let mut phase = phase;
            let start_fade_out =
                (phase == 1 && rad_pct >= 0.999 && ctr_pct >= 0.999 && release_pending)
                    || (phase == 2 && release_pending);
            if phase == 1 && rad_pct >= 0.999 && ctr_pct >= 0.999 && !release_pending {
                phase = 2;
            }
            if start_fade_out {
                phase = 3;
                let r = &pool.ripples[idx];
                let mut a = r.alpha_anim.borrow_mut();
                a.set_spec(AnimationSpec::tween(
                    Duration::from_millis(FADE_OUT_MS),
                    Easing::Linear,
                ));
                a.set_target(0.0);
                Self::register_driver(&format!("{base}:s{slot}:drv:a"), r.alpha_anim.clone());
            }
            pool.ripples[idx].phase = phase;

            if phase == 3 && fade_pct <= 0.01 {
                animation_driver::unregister(&format!("{base}:s{slot}:drv:a"));
                animation_driver::unregister(&format!("{base}:s{slot}:drv:r"));
                animation_driver::unregister(&format!("{base}:s{slot}:drv:c"));
                pool.ripples.remove(idx);
                continue;
            }

            let draw_alpha = if release_pending && phase == 1 {
                1.0f32
            } else {
                fade_pct
            };
            let ripple_alpha = self.config.pressed_alpha.unwrap_or(PRESS_ALPHA)
                * draw_alpha
                * alpha
                * self.config.alpha_scale.clamp(0.0, 1.0);
            idx += 1;
            if ripple_alpha <= 0.001 {
                continue;
            }

            let r = &pool.ripples[idx - 1];
            let current_radius = start_radius + (target_radius - start_radius) * rad_pct;
            let effective = if let Some(off) = self.config.press_offset {
                Vec2 {
                    x: r.origin.x - off.x,
                    y: r.origin.y - off.y,
                }
            } else {
                r.origin
            };
            let ox = rect.x + effective.x;
            let oy = rect.y + effective.y;
            let origin_scene = if bounded {
                Vec2 {
                    x: ox + (center_scene.x - ox) * ctr_pct,
                    y: oy + (center_scene.y - oy) * ctr_pct,
                }
            } else {
                center_scene
            };
            let draw_color = base_color.with_alpha_f32(ripple_alpha);
            if bounded {
                scene.nodes.push(SceneNode::PushClip {
                    rect,
                    radius,
                    op: repose_core::ClipOp::Intersect,
                });
            }
            scene.nodes.push(SceneNode::Ellipse {
                rect: Rect {
                    x: origin_scene.x - current_radius,
                    y: origin_scene.y - current_radius,
                    w: current_radius * 2.0,
                    h: current_radius * 2.0,
                },
                brush: draw_color.into(),
            });
            if bounded {
                scene.nodes.push(SceneNode::PopClip);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use repose_core::animation::{SystemClock, TestClock, set_clock};
    use repose_core::runtime::ComposeGuard;
    use repose_core::scope::Scope;
    use repose_core::{Interaction, MutableInteractionSource};
    use web_time::Instant;

    fn draw(node: &dyn IndicationDrawNode, scope: &Scope, scene: &mut Scene) {
        let guard = ComposeGuard::begin();
        scope.run(|| {
            node.draw(
                scene,
                Rect {
                    x: 0.0,
                    y: 0.0,
                    w: 100.0,
                    h: 100.0,
                },
                [Px::ZERO; 4],
                1.0,
            )
        });
        drop(guard);
    }

    #[test]
    fn held_ripple_survives_fade_in_completion() {
        let mut clock = TestClock { t: Instant::now() };
        set_clock(Box::new(clock.clone()));
        let source = MutableInteractionSource::new();
        let read_source = source.source();
        let factory = RippleNodeFactory {
            config: RippleConfig::default(),
            resolve_locals: false,
        };
        let node = factory.create(&read_source, 1);
        let scope = Scope::new();
        let mut scene = Scene::default();
        draw(node.as_ref(), &scope, &mut scene);
        scene.nodes.clear();

        let press = Interaction::new_press(Vec2 { x: 20.0, y: 20.0 });
        let press_id = match press {
            Interaction::Press(id, _) => id,
            _ => unreachable!(),
        };
        source.emit(press);
        draw(node.as_ref(), &scope, &mut scene);
        clock.t += Duration::from_millis(80);
        set_clock(Box::new(clock.clone()));
        animation_driver::tick();
        scene.nodes.clear();
        draw(node.as_ref(), &scope, &mut scene);
        assert!(
            scene
                .nodes
                .iter()
                .any(|node| matches!(node, SceneNode::Ellipse { .. }))
        );

        source.emit(Interaction::Release(press_id));
        clock.t += Duration::from_millis(80);
        set_clock(Box::new(clock.clone()));
        animation_driver::tick();
        scene.nodes.clear();
        draw(node.as_ref(), &scope, &mut scene);
        assert!(
            scene
                .nodes
                .iter()
                .any(|node| matches!(node, SceneNode::Ellipse { .. }))
        );

        let base = format!("rp:{:p}", read_source.stable_id());
        animation_driver::unregister(&format!("{base}:s0:drv:a"));
        animation_driver::unregister(&format!("{base}:s0:drv:r"));
        animation_driver::unregister(&format!("{base}:s0:drv:c"));
        scope.dispose();
        set_clock(Box::new(SystemClock));
    }

    #[test]
    fn hover_layer_stays_under_held_press() {
        let mut clock = TestClock { t: Instant::now() };
        set_clock(Box::new(clock.clone()));
        let source = MutableInteractionSource::new();
        let read_source = source.source();
        let node = RippleNodeFactory {
            config: RippleConfig::default(),
            resolve_locals: false,
        }
        .create(&read_source, 1);
        let scope = Scope::new();
        let mut scene = Scene::default();
        draw(node.as_ref(), &scope, &mut scene);
        scene.nodes.clear();

        source.emit(Interaction::HoverEnter);
        draw(node.as_ref(), &scope, &mut scene);
        clock.t += Duration::from_millis(20);
        set_clock(Box::new(clock.clone()));
        animation_driver::tick();
        source.emit(Interaction::new_press(Vec2 { x: 20.0, y: 20.0 }));
        draw(node.as_ref(), &scope, &mut scene);
        clock.t += Duration::from_millis(80);
        set_clock(Box::new(clock.clone()));
        animation_driver::tick();
        scene.nodes.clear();
        draw(node.as_ref(), &scope, &mut scene);

        let alphas: Vec<u8> = scene
            .nodes
            .iter()
            .filter_map(|node| match node {
                SceneNode::Ellipse {
                    brush: repose_core::Brush::Solid(color),
                    ..
                }
                | SceneNode::Rect {
                    brush: repose_core::Brush::Solid(color),
                    ..
                } => Some(color.3),
                _ => None,
            })
            .collect();
        assert!(
            alphas.contains(&20) && alphas.contains(&26),
            "hover and press layers must composite together, got {alphas:?} in {:?}",
            scene.nodes
        );

        let base = format!("rp:{:p}", read_source.stable_id());
        animation_driver::unregister(&format!("{base}:drv:la"));
        for suffix in ["a", "r", "c"] {
            animation_driver::unregister(&format!("{base}:s0:drv:{suffix}"));
        }
        scope.dispose();
        set_clock(Box::new(SystemClock));
    }

    #[test]
    fn focus_layer_follows_focus_visibility_and_hover_replaces_it() {
        let mut clock = TestClock { t: Instant::now() };
        set_clock(Box::new(clock.clone()));
        let source = MutableInteractionSource::new();
        let read_source = source.source();
        let node = RippleNodeFactory {
            config: RippleConfig::default(),
            resolve_locals: false,
        }
        .create(&read_source, 1);
        let scope = Scope::new();
        let mut scene = Scene::default();
        draw(node.as_ref(), &scope, &mut scene);
        scene.nodes.clear();

        let alphas = |scene: &Scene| {
            scene
                .nodes
                .iter()
                .filter_map(|node| match node {
                    SceneNode::Ellipse {
                        brush: repose_core::Brush::Solid(color),
                        ..
                    }
                    | SceneNode::Rect {
                        brush: repose_core::Brush::Solid(color),
                        ..
                    } => Some(color.3),
                    _ => None,
                })
                .collect::<Vec<u8>>()
        };

        source.emit(Interaction::Focus);
        draw(node.as_ref(), &scope, &mut scene);
        clock.t += Duration::from_millis(50);
        set_clock(Box::new(clock.clone()));
        animation_driver::tick();
        scene.nodes.clear();
        draw(node.as_ref(), &scope, &mut scene);
        assert!(
            alphas(&scene).is_empty(),
            "pointer mode never shows a focus layer"
        );

        repose_core::input::set_input_mode_default(repose_core::input::InputMode::Keyboard);
        draw(node.as_ref(), &scope, &mut scene);
        clock.t += Duration::from_millis(50);
        set_clock(Box::new(clock.clone()));
        animation_driver::tick();
        scene.nodes.clear();
        draw(node.as_ref(), &scope, &mut scene);
        assert_eq!(alphas(&scene), vec![26], "focus state layer at 0.10 alpha");

        source.emit(Interaction::HoverEnter);
        draw(node.as_ref(), &scope, &mut scene);
        clock.t += Duration::from_millis(20);
        set_clock(Box::new(clock.clone()));
        animation_driver::tick();
        scene.nodes.clear();
        draw(node.as_ref(), &scope, &mut scene);
        assert_eq!(
            alphas(&scene),
            vec![20],
            "newer hover replaces the focus layer at 0.08 alpha"
        );

        let base = format!("rp:{:p}", read_source.stable_id());
        animation_driver::unregister(&format!("{base}:drv:la"));
        for suffix in ["a", "r", "c"] {
            animation_driver::unregister(&format!("{base}:s0:drv:{suffix}"));
        }
        scope.dispose();
        set_clock(Box::new(SystemClock));
        repose_core::input::set_input_mode_default(repose_core::input::InputMode::Touch);
    }

    #[test]
    fn the_inset_focus_ring_is_opt_in() {
        let ring = FocusRing::inset(Color::WHITE, Color::BLACK);
        let resolved = with_focus_ring(Some(ring), || resolve_locals(RippleConfig::default()));
        assert_eq!(resolved.focus_ring, Some(ring), "the theme's ring applies");
        assert_eq!(resolve_locals(RippleConfig::default()).focus_ring, None);

        let explicit = FocusRing::inset(Color::from_rgb(1, 2, 3), Color::BLACK);
        let resolved = with_focus_ring(Some(ring), || {
            resolve_locals(RippleConfig {
                focus_ring: Some(explicit),
                ..Default::default()
            })
        });
        assert_eq!(
            resolved.focus_ring,
            Some(explicit),
            "a call-site ring wins over the theme"
        );
    }

    #[test]
    fn remount_after_press_does_not_replay_ripple() {
        let mut clock = TestClock { t: Instant::now() };
        set_clock(Box::new(clock.clone()));
        let source = MutableInteractionSource::new();
        let read_source = source.source();
        let factory = RippleNodeFactory {
            config: RippleConfig::default(),
            resolve_locals: false,
        };
        let node = factory.create(&read_source, 1);
        let scope = Scope::new();
        let mut scene = Scene::default();

        draw(node.as_ref(), &scope, &mut scene);
        scene.nodes.clear();

        let press = Interaction::new_press(Vec2 { x: 20.0, y: 20.0 });
        let press_id = match press {
            Interaction::Press(id, _) => id,
            _ => unreachable!(),
        };
        source.emit(press);
        draw(node.as_ref(), &scope, &mut scene);
        clock.t += Duration::from_millis(80);
        set_clock(Box::new(clock.clone()));
        animation_driver::tick();
        scene.nodes.clear();
        draw(node.as_ref(), &scope, &mut scene);
        assert!(
            scene
                .nodes
                .iter()
                .any(|node| matches!(node, SceneNode::Ellipse { .. }))
        );

        source.emit(Interaction::Release(press_id));

        // Frame where the control is hidden: its keyed ripple state is unread,
        // so the composer collects it while the interaction source survives.
        {
            let guard = ComposeGuard::begin();
            drop(guard);
        }

        clock.t += Duration::from_millis(80);
        set_clock(Box::new(clock.clone()));
        scene.nodes.clear();
        draw(node.as_ref(), &scope, &mut scene);
        clock.t += Duration::from_millis(80);
        set_clock(Box::new(clock.clone()));
        animation_driver::tick();
        scene.nodes.clear();
        draw(node.as_ref(), &scope, &mut scene);
        assert!(
            !scene
                .nodes
                .iter()
                .any(|node| matches!(node, SceneNode::Ellipse { .. })),
            "ripple replayed a press that predates the remounted node"
        );

        let base = format!("rp:{:p}", read_source.stable_id());
        animation_driver::unregister(&format!("{base}:s0:drv:a"));
        animation_driver::unregister(&format!("{base}:s0:drv:r"));
        animation_driver::unregister(&format!("{base}:s0:drv:c"));
        scope.dispose();
        set_clock(Box::new(SystemClock));
    }
}
