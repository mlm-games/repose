use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use crate::{Box, ViewExt, ZStack};
use repose_core::animation::Easing;
use repose_core::*;

use crate::anim::animate_f32_from;
use crate::anim::animate_vec2_from;

/// Vertical/horizontal alignment for expand/shrink transitions (0 = start, 1 = end).
pub type ExpandFrom = f32;

/// Describes how content enters the screen.
#[derive(Clone, Debug)]
pub enum EnterTransition {
    /// Fade from `initial_alpha` to 1. `spec` overrides the config spec when set.
    FadeIn {
        spec: Option<AnimationSpec>,
        initial_alpha: f32,
    },
    /// Slide from the given offset (dx, dy in [`Dp`]) to position (0,0).
    SlideIn {
        offset_x: Dp,
        offset_y: Dp,
        spec: Option<AnimationSpec>,
    },
    /// Scale from initial to 1.0 combined with fade from 0 to 1.
    ScaleIn {
        initial: f32,
        origin_x: f32,
        origin_y: f32,
        spec: Option<AnimationSpec>,
    },
    /// Animate layout height 0 -> full and clip (Compose `expandVertically`).
    /// Participates in layout: siblings reflow as the height animates.
    ExpandVertically {
        /// Clip content to the animated bounds (Compose default: true).
        clip: bool,
        /// 0.0 = top, 0.5 = center, 1.0 = bottom (Compose default: bottom).
        expand_from: ExpandFrom,
        spec: Option<AnimationSpec>,
    },
    /// Animate layout width 0 -> full and clip (Compose `expandHorizontally`).
    ExpandHorizontally {
        clip: bool,
        /// 0.0 = start/left, 1.0 = end/right.
        expand_from: ExpandFrom,
        spec: Option<AnimationSpec>,
    },
    /// Expand both axes (Compose `expandIn`).
    ExpandIn {
        clip: bool,
        spec: Option<AnimationSpec>,
    },
    /// Multiple enter transitions applied together (Compose `+`).
    Composite(Vec<EnterTransition>),
}

impl Default for EnterTransition {
    fn default() -> Self {
        Self::fade_in().and(Self::expand_in())
    }
}

impl EnterTransition {
    pub fn fade_in() -> Self {
        Self::FadeIn {
            spec: None,
            initial_alpha: 0.0,
        }
    }
    pub fn expand_vertically() -> Self {
        Self::ExpandVertically {
            clip: true,
            expand_from: 1.0,
            spec: None,
        }
    }
    pub fn expand_horizontally() -> Self {
        Self::ExpandHorizontally {
            clip: true,
            expand_from: 1.0,
            spec: None,
        }
    }
    pub fn expand_in() -> Self {
        Self::ExpandIn {
            clip: true,
            spec: None,
        }
    }
    pub fn slide_in(offset_x: Dp, offset_y: Dp) -> Self {
        Self::SlideIn {
            offset_x,
            offset_y,
            spec: None,
        }
    }
    pub fn scale_in(initial: f32) -> Self {
        Self::ScaleIn {
            initial,
            origin_x: 0.5,
            origin_y: 0.5,
            spec: None,
        }
    }
    pub fn scale_in_origin(initial: f32, origin_x: f32, origin_y: f32) -> Self {
        Self::ScaleIn {
            initial,
            origin_x,
            origin_y,
            spec: None,
        }
    }
    /// Compose-style `this + other`.
    pub fn and(self, other: Self) -> Self {
        match (self, other) {
            (Self::Composite(mut a), Self::Composite(b)) => {
                a.extend(b);
                Self::Composite(a)
            }
            (Self::Composite(mut a), b) => {
                a.push(b);
                Self::Composite(a)
            }
            (a, Self::Composite(mut b)) => {
                let mut v = vec![a];
                v.append(&mut b);
                Self::Composite(v)
            }
            (a, b) => Self::Composite(vec![a, b]),
        }
    }
}

impl std::ops::Add for EnterTransition {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        self.and(other)
    }
}

/// Describes how content exits the screen.
#[derive(Clone, Debug)]
pub enum ExitTransition {
    /// Fade from alpha 1 to 0. `spec` overrides the config spec when set.
    FadeOut { spec: Option<AnimationSpec> },
    /// Slide from position (0,0) to the given offset (dx, dy in [`Dp`]).
    SlideOut {
        offset_x: Dp,
        offset_y: Dp,
        spec: Option<AnimationSpec>,
    },
    /// Scale from 1.0 to target combined with fade from 1 to 0.
    ScaleOut {
        target: f32,
        origin_x: f32,
        origin_y: f32,
        spec: Option<AnimationSpec>,
    },
    /// Animate layout height full -> 0 and clip (Compose `shrinkVertically`).
    ShrinkVertically {
        clip: bool,
        /// 0.0 = toward top, 1.0 = toward bottom (Compose default: bottom).
        shrink_towards: ExpandFrom,
        spec: Option<AnimationSpec>,
    },
    /// Animate layout width full -> 0 and clip (Compose `shrinkHorizontally`).
    ShrinkHorizontally {
        clip: bool,
        shrink_towards: ExpandFrom,
        spec: Option<AnimationSpec>,
    },
    /// Shrink both axes (Compose `shrinkOut`).
    ShrinkOut {
        clip: bool,
        spec: Option<AnimationSpec>,
    },
    /// Multiple exit transitions applied together (Compose `+`).
    Composite(Vec<ExitTransition>),
    /// Remove instantly without animation (Compose `ExitTransition.None`).
    None,
}

impl Default for ExitTransition {
    fn default() -> Self {
        Self::fade_out().and(Self::shrink_out())
    }
}

impl ExitTransition {
    pub fn fade_out() -> Self {
        Self::FadeOut { spec: None }
    }
    pub fn shrink_vertically() -> Self {
        Self::ShrinkVertically {
            clip: true,
            shrink_towards: 1.0,
            spec: None,
        }
    }
    pub fn shrink_horizontally() -> Self {
        Self::ShrinkHorizontally {
            clip: true,
            shrink_towards: 1.0,
            spec: None,
        }
    }
    pub fn shrink_out() -> Self {
        Self::ShrinkOut {
            clip: true,
            spec: None,
        }
    }
    pub fn slide_out(offset_x: Dp, offset_y: Dp) -> Self {
        Self::SlideOut {
            offset_x,
            offset_y,
            spec: None,
        }
    }
    pub fn scale_out(target: f32) -> Self {
        Self::ScaleOut {
            target,
            origin_x: 0.5,
            origin_y: 0.5,
            spec: None,
        }
    }
    pub fn scale_out_origin(target: f32, origin_x: f32, origin_y: f32) -> Self {
        Self::ScaleOut {
            target,
            origin_x,
            origin_y,
            spec: None,
        }
    }
    /// Compose `ExitTransition.None`: remove instantly, no animation.
    pub fn none() -> Self {
        Self::None
    }
    /// Compose-style `this + other`.
    pub fn and(self, other: Self) -> Self {
        match (self, other) {
            (Self::Composite(mut a), Self::Composite(b)) => {
                a.extend(b);
                Self::Composite(a)
            }
            (Self::Composite(mut a), b) => {
                a.push(b);
                Self::Composite(a)
            }
            (a, Self::Composite(mut b)) => {
                let mut v = vec![a];
                v.append(&mut b);
                Self::Composite(v)
            }
            (a, b) => Self::Composite(vec![a, b]),
        }
    }
}

impl std::ops::Add for ExitTransition {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        self.and(other)
    }
}

/// Compose `fadeIn(animationSpec)`.
#[allow(non_snake_case)]
pub fn fadeIn(spec: AnimationSpec) -> EnterTransition {
    EnterTransition::FadeIn {
        spec: Some(spec),
        initial_alpha: 0.0,
    }
}

/// Compose `fadeIn(animationSpec, initialAlpha)`.
#[allow(non_snake_case)]
pub fn fadeInFrom(spec: AnimationSpec, initial_alpha: f32) -> EnterTransition {
    EnterTransition::FadeIn {
        spec: Some(spec),
        initial_alpha,
    }
}

/// Compose `fadeOut(animationSpec)`.
#[allow(non_snake_case)]
pub fn fadeOut(spec: AnimationSpec) -> ExitTransition {
    ExitTransition::FadeOut { spec: Some(spec) }
}

/// Compose `expandVertically(animationSpec)` (expands from the bottom, clipped).
#[allow(non_snake_case)]
pub fn expandVertically(spec: AnimationSpec) -> EnterTransition {
    EnterTransition::ExpandVertically {
        clip: true,
        expand_from: 1.0,
        spec: Some(spec),
    }
}

/// Compose `shrinkVertically(animationSpec)` (shrinks toward the bottom, clipped).
#[allow(non_snake_case)]
pub fn shrinkVertically(spec: AnimationSpec) -> ExitTransition {
    ExitTransition::ShrinkVertically {
        clip: true,
        shrink_towards: 1.0,
        spec: Some(spec),
    }
}

#[derive(Clone)]
pub struct CrossfadeConfig {
    pub key: String,
    pub spec: AnimationSpec,
}

impl Default for CrossfadeConfig {
    fn default() -> Self {
        Self {
            key: "crossfade".into(),
            spec: AnimationSpec::default(),
        }
    }
}

/// Crossfades between two pieces of content when `target` changes.
///
/// When the target state changes, the old content fades out while the new
/// content fades in, with no other transforms applied.
pub fn Crossfade<T, F>(target: T, config: CrossfadeConfig, content: F) -> View
where
    T: PartialEq + Clone + 'static,
    F: Fn(T) -> View + 'static,
{
    let key = config.key;
    let spec = config.spec;

    let prev = remember_with_key(format!("cf_prev:{key}"), || RefCell::new(target.clone()));
    let old_content =
        remember_with_key(format!("cf_old_view:{key}"), || RefCell::new(None::<View>));
    let version = remember_with_key(format!("cf_version:{key}"), || RefCell::new(0u64));

    let is_new = *prev.borrow() != target;
    if is_new {
        let _old_ver = *version.borrow();
        let mut prev_view = content(prev.borrow().clone());
        prev_view.scope_key = None;
        prev_view.modifier.repaint_boundary = true;
        old_content.borrow_mut().replace(prev_view);
        prev.borrow_mut().clone_from(&target);
        *version.borrow_mut() += 1;
    }

    let v = *version.borrow();
    let mut new_view = content(target.clone());
    new_view.scope_key = None;
    new_view.modifier.repaint_boundary = true;

    // Exit: versioned key ensures fresh animation state per transition.
    let old_view = {
        let mut oc = old_content.borrow_mut();
        if let Some(ref ov) = *oc {
            let exit_alpha = animate_f32_from(format!("cf_exit:{key}:v{v}"), 1.0, 0.0, spec);
            if exit_alpha > 0.005 {
                let mut exit_box = Box(Modifier::new()
                    .fill_max_size()
                    .alpha(exit_alpha)
                    .hit_passthrough())
                .child(ov.clone());
                exit_box.modifier.key = Some(transition_child_key(&key, v, "cf_exit"));
                Some(exit_box)
            } else {
                *oc = None;
                None
            }
        } else {
            None
        }
    };

    // Enter: versioned key ensures fade-in starts at 0 on each transition.
    let enter_alpha = animate_f32_from(format!("cf_enter:{key}:v{v}"), 0.0, 1.0, spec);
    let mut enter_box = Box(Modifier::new().fill_max_size().alpha(enter_alpha)).child(new_view);
    enter_box.modifier.key = Some(transition_child_key(&key, v, "cf_enter"));

    match old_view {
        Some(ov) => ZStack(Modifier::new().fill_max_size()).child((ov, enter_box)),
        None => enter_box,
    }
}

#[derive(Clone)]
pub struct AnimatedContentConfig {
    pub key: String,
    pub spec: AnimationSpec,
    pub enter: EnterTransition,
    pub exit: ExitTransition,
}

impl Default for AnimatedContentConfig {
    fn default() -> Self {
        let enter_spec = AnimationSpec {
            duration: std::time::Duration::from_millis(220),
            easing: Easing::FastOutSlowIn,
            delay: std::time::Duration::from_millis(90),
            spring: None,
            repeat: None,
        };
        Self {
            key: "anim_content".into(),
            spec: AnimationSpec::default(),
            enter: EnterTransition::Composite(vec![
                EnterTransition::FadeIn {
                    spec: Some(enter_spec),
                    initial_alpha: 0.0,
                },
                EnterTransition::ScaleIn {
                    initial: 0.92,
                    origin_x: 0.5,
                    origin_y: 0.5,
                    spec: Some(enter_spec),
                },
            ]),
            exit: ExitTransition::FadeOut {
                spec: Some(AnimationSpec {
                    duration: std::time::Duration::from_millis(90),
                    easing: Easing::FastOutSlowIn,
                    delay: std::time::Duration::ZERO,
                    spring: None,
                    repeat: None,
                }),
            },
        }
    }
}

/// Stable child key for tree reconciliation during animated transitions.
fn transition_child_key(key: &str, version: u64, tag: &str) -> u64 {
    let mut h = DefaultHasher::new();
    key.hash(&mut h);
    version.hash(&mut h);
    tag.hash(&mut h);
    h.finish()
}

/// Keep the child's fill constraints without expanding wrap-content children.
fn flow_mod(content: &View) -> Modifier {
    let m = &content.modifier;
    let mut modifier = Modifier::new();
    let explicit_size = m.size.is_some() || m.required_size.is_some();
    if !explicit_size
        && m.width.is_none()
        && let Some(frac) = m.fill_max_w.or(m.fill_max)
    {
        modifier = modifier.fill_max_width_frac(frac);
    }
    if !explicit_size
        && m.height.is_none()
        && let Some(frac) = m.fill_max_h.or(m.fill_max)
    {
        modifier = modifier.fill_max_height_frac(frac);
    }
    modifier
}

fn animated_flow_mod(mut content: View) -> (Modifier, View) {
    let mut modifier = flow_mod(&content);
    let m = &content.modifier;
    modifier.position_type = m.position_type;
    modifier.offset_left = m.offset_left;
    modifier.offset_right = m.offset_right;
    modifier.offset_top = m.offset_top;
    modifier.offset_bottom = m.offset_bottom;
    content.modifier.position_type = None;
    content.modifier.offset_left = None;
    content.modifier.offset_right = None;
    content.modifier.offset_top = None;
    content.modifier.offset_bottom = None;
    (modifier, content)
}

/// Hit tests must pass through so a closing overlay can never steal clicks
/// from content that appears beneath it.
fn fill_wrapper_mod(content: &View) -> Modifier {
    let m = &content.modifier;
    if m.fill_max.is_some() || m.fill_max_w.is_some() || m.fill_max_h.is_some() {
        Modifier::new().fill_max_size()
    } else {
        Modifier::new()
    }
}

fn exit_mod_fill(content: &View) -> Modifier {
    fill_wrapper_mod(content).hit_passthrough()
}

/// In-flow variant for exiting content in a Column/Row.
fn exit_mod_flow(content: View) -> (Modifier, View) {
    let (m, view) = animated_flow_mod(content);
    (m.hit_passthrough(), view)
}

/// Which axis an expand/shrink transition animates.
#[derive(Clone, Copy)]
enum SizeAxis {
    Vertical,
    Horizontal,
    Both,
}

/// Layout-true expand/shrink: the outer node reports an animated size (so
/// siblings in the parent `Column` reflow smoothly) while the content keeps its
/// natural measured size and is clipped to the animated bounds.
///
/// The natural size is measured via `on_size_changed` the first time the content
/// is composed at full size; afterwards it is remembered (`measure_key`) and
/// reused by both enter and exit animations.
#[allow(clippy::too_many_arguments)]
fn apply_size_fraction(
    measure_key: &str,
    anim_key: &str,
    axis: SizeAxis,
    from: f32,
    to: f32,
    clip: bool,
    align: f32,
    spec: AnimationSpec,
    view: View,
) -> View {
    let full_w = remember_mutable_with_key(format!("{measure_key}:w"), || 0.0f32);
    let full_h = remember_mutable_with_key(format!("{measure_key}:h"), || 0.0f32);

    let mut have = match axis {
        SizeAxis::Vertical => Px(*full_h.get()).to_dp().0 > 0.5,
        SizeAxis::Horizontal => Px(*full_w.get()).to_dp().0 > 0.5,
        SizeAxis::Both => Px(*full_w.get()).to_dp().0 > 0.5 && Px(*full_h.get()).to_dp().0 > 0.5,
    };
    if !have {
        let mut engine = crate::layout::LayoutEngine::new();
        let (w_px, h_px) =
            engine.intrinsic_size(&view, crate::layout::IntrinsicSizeMode::MaxContent);
        let w = w_px;
        let h = h_px;
        match axis {
            SizeAxis::Vertical => {
                if Px(h).to_dp().0 > 0.5 {
                    full_h.set_neq(h);
                    have = true;
                }
            }
            SizeAxis::Horizontal => {
                if Px(w).to_dp().0 > 0.5 {
                    full_w.set_neq(w);
                    have = true;
                }
            }
            SizeAxis::Both => {
                if Px(w).to_dp().0 > 0.5 && Px(h).to_dp().0 > 0.5 {
                    full_w.set_neq(w);
                    full_h.set_neq(h);
                    have = true;
                }
            }
        }
    }

    let progress = if have {
        animate_f32_from(anim_key, from, to, spec)
    } else {
        from
    };

    let capture = {
        let fw = full_w.clone();
        let fh = full_h.clone();
        move |sz: Vec2| {
            if Px(sz.x).to_dp().0 > 0.5 {
                fw.set_neq(sz.x);
            }
            if Px(sz.y).to_dp().0 > 0.5 {
                fh.set_neq(sz.y);
            }
        }
    };

    let settled = from < to && progress >= 0.999;

    let full_w = Px(*full_w.get()).to_dp().0;
    let full_h = Px(*full_h.get()).to_dp().0;

    let shown_w = match axis {
        SizeAxis::Vertical => full_w,
        SizeAxis::Horizontal | SizeAxis::Both => full_w * progress,
    };
    let shown_h = match axis {
        SizeAxis::Horizontal => full_h,
        SizeAxis::Vertical | SizeAxis::Both => full_h * progress,
    };

    let mut outer = flow_mod(&view).flex_shrink(0.0);
    if !have || settled {
        // Not measured yet (first composition): lay out at natural size so
        // `on_size_changed` can capture the true size, staying clipped. The
        // companion fade keeps this frame invisible. When settled (enter done),
        // release the fixed size and keep refreshing the measure while open.
        outer = outer.on_size_changed(capture);
    } else {
        match axis {
            SizeAxis::Vertical => {
                outer = outer.height(Dp(shown_h.max(0.0)));
            }
            SizeAxis::Horizontal => {
                outer = outer.width(Dp(shown_w.max(0.0)));
            }
            SizeAxis::Both => {
                outer = outer.size(Dp(shown_w.max(0.0)), Dp(shown_h.max(0.0)));
            }
        }
    }
    if clip {
        outer = outer.overflow(repose_core::Overflow::Clip);
    }

    // Inner keeps its full natural size and must not shrink into the animating
    // window; the outer bounds clip hides the overflow. This is what makes the
    // content get *clipped* (Compose `expandVertically`) instead of squashing.
    let align = align.clamp(0.0, 1.0);
    let ox = match axis {
        SizeAxis::Vertical => 0.0,
        SizeAxis::Horizontal | SizeAxis::Both => (shown_w - full_w) * align,
    };
    let oy = match axis {
        SizeAxis::Horizontal => 0.0,
        SizeAxis::Vertical | SizeAxis::Both => (shown_h - full_h) * align,
    };
    let mut inner = flow_mod(&view).flex_shrink(0.0);
    if have && !settled {
        match axis {
            SizeAxis::Vertical => {
                inner = inner.height(Dp(full_h));
            }
            SizeAxis::Horizontal => {
                inner = inner.width(Dp(full_w));
            }
            SizeAxis::Both => {
                inner = inner.size(Dp(full_w), Dp(full_h));
            }
        }
    }
    if ox.abs() > 0.01 || oy.abs() > 0.01 {
        inner = inner.translate(Dp(ox).to_px().0, Dp(oy).to_px().0);
    }

    Box(outer).child(Box(inner).child(view))
}

/// Animates between different content based on the `target_state`, with
/// configurable enter and exit transitions.
///
/// When the target state changes, the old content animates out using the
/// `exit` transition while the new content animates in using the `enter`
/// transition. During the transition both are stacked on top of each other.
pub fn AnimatedContent<T, F>(target_state: T, content: F, config: AnimatedContentConfig) -> View
where
    T: PartialEq + Clone + 'static,
    F: Fn(T) -> View + 'static,
{
    let key = config.key;
    let spec = config.spec;
    let enter = config.enter;
    let exit = config.exit;

    let prev = remember_with_key(format!("ac_prev:{key}"), || {
        RefCell::new(target_state.clone())
    });
    let old_content =
        remember_with_key(format!("ac_old_view:{key}"), || RefCell::new(None::<View>));
    let version = remember_with_key(format!("ac_version:{key}"), || RefCell::new(0u64));

    let is_new = *prev.borrow() != target_state;
    if is_new {
        let _old_ver = *version.borrow();
        let mut prev_view = content(prev.borrow().clone());
        prev_view.scope_key = None;
        prev_view.modifier.repaint_boundary = true;
        old_content.borrow_mut().replace(prev_view);
        prev.borrow_mut().clone_from(&target_state);
        *version.borrow_mut() += 1;
    }

    let v = *version.borrow();
    let mut new_view = content(target_state.clone());
    new_view.scope_key = None;
    new_view.modifier.repaint_boundary = true;
    let mut new_view = apply_enter(&key, v, &enter, &spec, new_view, true, false);
    new_view.modifier.key = Some(transition_child_key(&key, v, "ac_enter"));

    let old_view = {
        let mut oc = old_content.borrow_mut();
        if let Some(ref ov) = *oc {
            // Check if exit is already done (read-only, no side effects).
            if exit_animation_done(&key, v, &exit) {
                *oc = None;
                None
            } else {
                let mut exit_view = apply_exit(&key, v, &exit, &spec, ov.clone(), true, false);
                exit_view.modifier.key = Some(transition_child_key(&key, v, "ac_exit"));
                Some(exit_view)
            }
        } else {
            None
        }
    };

    match old_view {
        Some(ov) => ZStack(Modifier::new().fill_max_size()).child((ov, new_view)),
        None => new_view,
    }
}

fn spec_or(variant: Option<AnimationSpec>, fallback: &AnimationSpec) -> AnimationSpec {
    variant.unwrap_or(*fallback)
}

/// Applies an enter transition. `fill` wraps content in a full-size box
/// (AnimatedContent stacking); otherwise the wrapper respects the content's
/// flow modifiers (AnimatedVisibility in-flow). `single` is set for members
/// of a composite, where scale does not add its own fade.
fn apply_enter(
    key: &str,
    version: u64,
    enter: &EnterTransition,
    spec: &AnimationSpec,
    view: View,
    fill: bool,
    single: bool,
) -> View {
    match enter {
        EnterTransition::FadeIn {
            spec: vspec,
            initial_alpha,
        } => {
            let val = animate_f32_from(
                format!("{key}:v{version}:enter:fade"),
                *initial_alpha,
                1.0,
                spec_or(*vspec, spec),
            );
            if fill {
                Box(fill_wrapper_mod(&view).alpha(val)).child(view)
            } else {
                let (m, view) = animated_flow_mod(view);
                Box(m.alpha(val)).child(view)
            }
        }
        EnterTransition::SlideIn {
            offset_x,
            offset_y,
            spec: vspec,
        } => {
            let offset = animate_vec2_from(
                format!("{key}:v{version}:enter:slide"),
                Vec2 {
                    x: offset_x.to_px().0,
                    y: offset_y.to_px().0,
                },
                Vec2::default(),
                spec_or(*vspec, spec),
            );
            if fill {
                Box(fill_wrapper_mod(&view).translate_vec2(offset)).child(view)
            } else {
                let (m, view) = animated_flow_mod(view);
                Box(m.translate_vec2(offset)).child(view)
            }
        }
        EnterTransition::ScaleIn {
            initial,
            origin_x,
            origin_y,
            spec: vspec,
        } => {
            let s = spec_or(*vspec, spec);
            let scale = animate_f32_from(format!("{key}:v{version}:enter:scale"), *initial, 1.0, s);
            let fade = if single {
                1.0
            } else {
                animate_f32_from(format!("{key}:v{version}:enter:fade"), 0.0, 1.0, s)
            };
            if fill {
                Box(fill_wrapper_mod(&view)
                    .transform_origin(*origin_x, *origin_y)
                    .scale(scale)
                    .alpha(fade))
                .child(view)
            } else {
                let (m, view) = animated_flow_mod(view);
                Box(m
                    .transform_origin(*origin_x, *origin_y)
                    .scale(scale)
                    .alpha(fade))
                .child(view)
            }
        }
        EnterTransition::ExpandVertically {
            clip,
            expand_from,
            spec: vspec,
        } => apply_size_fraction(
            &format!("{key}:meas"),
            &format!("{key}:v{version}:enter:expand_v"),
            SizeAxis::Vertical,
            0.0,
            1.0,
            *clip,
            *expand_from,
            spec_or(*vspec, spec),
            view,
        ),
        EnterTransition::ExpandHorizontally {
            clip,
            expand_from,
            spec: vspec,
        } => apply_size_fraction(
            &format!("{key}:meas"),
            &format!("{key}:v{version}:enter:expand_h"),
            SizeAxis::Horizontal,
            0.0,
            1.0,
            *clip,
            *expand_from,
            spec_or(*vspec, spec),
            view,
        ),
        EnterTransition::ExpandIn { clip, spec: vspec } => apply_size_fraction(
            &format!("{key}:meas"),
            &format!("{key}:v{version}:enter:expand_in"),
            SizeAxis::Both,
            0.0,
            1.0,
            *clip,
            1.0,
            spec_or(*vspec, spec),
            view,
        ),
        EnterTransition::Composite(transitions) => {
            let mut v = view;
            for t in transitions {
                v = apply_enter(key, version, t, spec, v, fill, true);
            }
            v
        }
    }
}

/// Applies an exit transition; see [`apply_enter`] for `fill`/`single`.
fn apply_exit(
    key: &str,
    version: u64,
    exit: &ExitTransition,
    spec: &AnimationSpec,
    view: View,
    fill: bool,
    single: bool,
) -> View {
    match exit {
        ExitTransition::FadeOut { spec: vspec } => {
            let val = animate_f32_from(
                format!("{key}:v{version}:exit:fade"),
                1.0,
                0.0,
                spec_or(*vspec, spec),
            );
            if fill {
                Box(exit_mod_fill(&view).alpha(val)).child(view)
            } else {
                let (m, view) = exit_mod_flow(view);
                Box(m.alpha(val)).child(view)
            }
        }
        ExitTransition::SlideOut {
            offset_x,
            offset_y,
            spec: vspec,
        } => {
            let offset = animate_vec2_from(
                format!("{key}:v{version}:exit:slide"),
                Vec2::default(),
                Vec2 {
                    x: offset_x.to_px().0,
                    y: offset_y.to_px().0,
                },
                spec_or(*vspec, spec),
            );
            if fill {
                Box(exit_mod_fill(&view).translate_vec2(offset)).child(view)
            } else {
                let (m, view) = exit_mod_flow(view);
                Box(m.translate_vec2(offset)).child(view)
            }
        }
        ExitTransition::ScaleOut {
            target,
            origin_x,
            origin_y,
            spec: vspec,
        } => {
            let s = spec_or(*vspec, spec);
            let scale = animate_f32_from(format!("{key}:v{version}:exit:scale"), 1.0, *target, s);
            let fade = if single {
                1.0
            } else {
                animate_f32_from(format!("{key}:v{version}:exit:fade"), 1.0, 0.0, s)
            };
            if fill {
                Box(exit_mod_fill(&view)
                    .transform_origin(*origin_x, *origin_y)
                    .scale(scale)
                    .alpha(fade))
                .child(view)
            } else {
                let (m, view) = exit_mod_flow(view);
                Box(m
                    .transform_origin(*origin_x, *origin_y)
                    .scale(scale)
                    .alpha(fade))
                .child(view)
            }
        }
        ExitTransition::ShrinkVertically {
            clip,
            shrink_towards,
            spec: vspec,
        } => apply_size_fraction(
            &format!("{key}:meas"),
            &format!("{key}:v{version}:exit:expand_v"),
            SizeAxis::Vertical,
            1.0,
            0.0,
            *clip,
            *shrink_towards,
            spec_or(*vspec, spec),
            view,
        ),
        ExitTransition::ShrinkHorizontally {
            clip,
            shrink_towards,
            spec: vspec,
        } => apply_size_fraction(
            &format!("{key}:meas"),
            &format!("{key}:v{version}:exit:expand_h"),
            SizeAxis::Horizontal,
            1.0,
            0.0,
            *clip,
            *shrink_towards,
            spec_or(*vspec, spec),
            view,
        ),
        ExitTransition::ShrinkOut { clip, spec: vspec } => apply_size_fraction(
            &format!("{key}:meas"),
            &format!("{key}:v{version}:exit:expand_in"),
            SizeAxis::Both,
            1.0,
            0.0,
            *clip,
            1.0,
            spec_or(*vspec, spec),
            view,
        ),
        ExitTransition::None => Box(Modifier::new().gone()),
        ExitTransition::Composite(transitions) => {
            let mut v = view;
            for t in transitions {
                v = apply_exit(key, version, t, spec, v, fill, true);
            }
            v
        }
    }
}

/// Read the current value of an `animate_f32` animation without advancing it.
/// Returns `None` if the animation is still running or the entry doesn't exist.
fn read_anim_value(key: &str, default: f32) -> Option<f32> {
    let anim = remember_state_with_key::<AnimatedValue<f32>>(format!("anim:f32:{key}"), || {
        AnimatedValue::new(default, AnimationSpec::default())
    });
    let a = anim.borrow();
    if a.is_animating() {
        None
    } else {
        Some(*a.get())
    }
}

fn read_anim_vec2_value(key: &str, default: Vec2) -> Option<Vec2> {
    let anim = remember_state_with_key::<AnimatedValue<Vec2>>(format!("anim:vec2:{key}"), || {
        AnimatedValue::new(default, AnimationSpec::default())
    });
    let a = anim.borrow();
    if a.is_animating() {
        None
    } else {
        Some(*a.get())
    }
}

/// Check whether an exit animation has completed (read-only, no advancement).
fn exit_animation_done(key: &str, version: u64, exit: &ExitTransition) -> bool {
    match exit {
        ExitTransition::FadeOut { .. } => {
            read_anim_value(&format!("{key}:v{version}:exit:fade"), 1.0)
                .map(|v| v < 0.005)
                .unwrap_or(false)
        }
        ExitTransition::SlideOut {
            offset_x, offset_y, ..
        } => {
            let target = Vec2 {
                x: offset_x.to_px().0,
                y: offset_y.to_px().0,
            };
            read_anim_vec2_value(&format!("{key}:v{version}:exit:slide"), Vec2::default())
                .map(|v| (v.x - target.x).abs() < 0.5 && (v.y - target.y).abs() < 0.5)
                .unwrap_or(false)
        }
        ExitTransition::ScaleOut { target, .. } => {
            let done_scale = read_anim_value(&format!("{key}:v{version}:exit:scale"), 1.0)
                .map(|v| (v - target).abs() < 0.005)
                .unwrap_or(false);
            let done_fade = read_anim_value(&format!("{key}:v{version}:exit:fade"), 1.0)
                .map(|v| v < 0.005)
                .unwrap_or(false);
            done_scale && done_fade
        }
        ExitTransition::ShrinkVertically { .. } => {
            read_anim_value(&format!("{key}:v{version}:exit:expand_v"), 1.0)
                .map(|v| v < 0.005)
                .unwrap_or(false)
        }
        ExitTransition::ShrinkHorizontally { .. } => {
            read_anim_value(&format!("{key}:v{version}:exit:expand_h"), 1.0)
                .map(|v| v < 0.005)
                .unwrap_or(false)
        }
        ExitTransition::ShrinkOut { .. } => {
            read_anim_value(&format!("{key}:v{version}:exit:expand_in"), 1.0)
                .map(|v| v < 0.005)
                .unwrap_or(false)
        }
        ExitTransition::None => true,
        ExitTransition::Composite(ts) => ts.iter().all(|t| exit_animation_done(key, version, t)),
    }
}

#[derive(Clone)]
pub struct AnimatedVisibilityConfig {
    pub key: String,
    pub spec: AnimationSpec,
    pub enter: EnterTransition,
    pub exit: ExitTransition,
}

impl Default for AnimatedVisibilityConfig {
    fn default() -> Self {
        Self {
            key: "anim_vis".into(),
            spec: AnimationSpec::default(),
            enter: EnterTransition::default(),
            exit: ExitTransition::default(),
        }
    }
}

impl AnimatedVisibilityConfig {
    pub fn with_key(key: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            ..Default::default()
        }
    }
}

/// Shows or hides content with animated enter/exit transitions.
///
/// When `visible` becomes `true`, the content enters using the specified `enter`
/// transition. When it becomes `false`, the content exits using the specified `exit`
/// transition.
pub fn AnimatedVisibility(visible: bool, content: View, config: AnimatedVisibilityConfig) -> View {
    let key = config.key;
    let spec = config.spec;
    let enter = config.enter;
    let exit = config.exit;

    let old_content = remember_with_key(format!("av_old:{key}"), || RefCell::new(None::<View>));
    let version = remember_with_key(format!("av_ver:{key}"), || RefCell::new(0u64));
    let prev = remember_with_key(format!("av_prev:{key}"), || RefCell::new(visible));

    // Detect transition
    if *prev.borrow() != visible {
        if !visible {
            // Going hidden: capture current content for exit animation
            let mut captured = content.clone();
            captured.scope_key = None;
            captured.modifier.repaint_boundary = true;
            old_content.borrow_mut().replace(captured);
        } else {
            // Re-opening: drop any pending exit snapshot so enter starts clean.
            *old_content.borrow_mut() = None;
        }
        *version.borrow_mut() += 1;
        prev.borrow_mut().clone_from(&visible);
    }

    let v = *version.borrow();

    // Handle exiting old content
    let exiting = {
        let mut oc = old_content.borrow_mut();
        if let Some(ref old) = *oc {
            if exit_animation_done(&key, v, &exit) {
                *oc = None;
                None
            } else {
                let mut exit_view = apply_exit(&key, v, &exit, &spec, old.clone(), false, false);
                exit_view.modifier.key = Some(transition_child_key(&key, v, "av_exit"));
                Some(exit_view)
            }
        } else {
            None
        }
    };

    if visible {
        let mut content = content;
        content.scope_key = None;
        content.modifier.repaint_boundary = true;
        let mut entering = if v > 0 {
            apply_enter(&key, v, &enter, &spec, content, false, false)
        } else {
            content
        };
        entering.modifier.key = Some(transition_child_key(&key, v, "av_enter"));
        entering
    } else {
        exiting.unwrap_or_else(|| Box(Modifier::new().gone()))
    }
}

/// Like [`AnimatedVisibility`], but the content is built lazily: the closure
/// runs only while visible (and once at the hide transition, to capture the
/// exit snapshot), mirroring Compose, where the content lambda is not
/// invoked at all once the exit has finished. Use when building the content
/// has side effects that must not run while hidden.
pub fn AnimatedVisibilityLazy<F>(
    visible: bool,
    mut content: F,
    config: AnimatedVisibilityConfig,
) -> View
where
    F: FnMut() -> View,
{
    let key = config.key;
    let spec = config.spec;
    let enter = config.enter;
    let exit = config.exit;

    let old_content = remember_with_key(format!("av_old:{key}"), || RefCell::new(None::<View>));
    let version = remember_with_key(format!("av_ver:{key}"), || RefCell::new(0u64));
    let prev = remember_with_key(format!("av_prev:{key}"), || RefCell::new(visible));

    if *prev.borrow() != visible {
        if !visible {
            let mut captured = content();
            captured.scope_key = None;
            captured.modifier.repaint_boundary = true;
            old_content.borrow_mut().replace(captured);
        } else {
            *old_content.borrow_mut() = None;
        }
        *version.borrow_mut() += 1;
        prev.borrow_mut().clone_from(&visible);
    }

    let v = *version.borrow();

    let exiting = {
        let mut oc = old_content.borrow_mut();
        if let Some(ref old) = *oc {
            if exit_animation_done(&key, v, &exit) {
                *oc = None;
                None
            } else {
                let mut exit_view = apply_exit(&key, v, &exit, &spec, old.clone(), false, false);
                exit_view.modifier.key = Some(transition_child_key(&key, v, "av_exit"));
                Some(exit_view)
            }
        } else {
            None
        }
    };

    if visible {
        let mut content = content();
        content.scope_key = None;
        content.modifier.repaint_boundary = true;
        let mut entering = if v > 0 {
            apply_enter(&key, v, &enter, &spec, content, false, false)
        } else {
            content
        };
        entering.modifier.key = Some(transition_child_key(&key, v, "av_enter"));
        entering
    } else {
        exiting.unwrap_or_else(|| Box(Modifier::new().gone()))
    }
}
