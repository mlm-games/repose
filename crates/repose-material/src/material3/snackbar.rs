#![allow(non_snake_case)]

use std::rc::Rc;

use crate::{Icon, Symbol};
use repose_core::*;
use repose_ui::{
    Box, Column, Row, Text, TextStyle, ViewExt,
    anim::animate_f32_from,
    overlay::{SnackbarAction, SnackbarController, SnackbarRequest},
};

use super::l10n::{self, MaterialString};
use super::*;

/// Configuration for [`Snackbar`].
#[derive(Clone)]
pub struct SnackbarConfig {
    pub container_color: Color,
    pub content_color: Color,
    pub action_color: Color,
    pub dismiss_action_content_color: Color,
    pub action_on_new_line: bool,
    /// Whether a close (dismiss) icon button is shown at the end.
    pub show_dismiss_action: bool,
    /// Called when the dismiss icon is clicked.
    pub on_dismiss: Option<Rc<dyn Fn()>>,
    pub shape_radius: Dp,
    pub min_height: Dp,
    pub min_width: Dp,
    pub max_width: Dp,
}

impl std::fmt::Debug for SnackbarConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SnackbarConfig")
            .field("container_color", &self.container_color)
            .field("content_color", &self.content_color)
            .field("action_color", &self.action_color)
            .field(
                "dismiss_action_content_color",
                &self.dismiss_action_content_color,
            )
            .field("action_on_new_line", &self.action_on_new_line)
            .field("show_dismiss_action", &self.show_dismiss_action)
            .field("on_dismiss", &self.on_dismiss.as_ref().map(|_| ".."))
            .field("shape_radius", &self.shape_radius)
            .field("min_height", &self.min_height)
            .field("min_width", &self.min_width)
            .field("max_width", &self.max_width)
            .finish()
    }
}

impl Default for SnackbarConfig {
    fn default() -> Self {
        Self {
            container_color: SnackbarDefaults::container_color(),
            content_color: SnackbarDefaults::content_color(),
            action_color: SnackbarDefaults::action_color(),
            dismiss_action_content_color: SnackbarDefaults::dismiss_action_content_color(),
            action_on_new_line: false,
            show_dismiss_action: false,
            on_dismiss: None,
            shape_radius: SnackbarDefaults::SHAPE_RADIUS,
            min_height: SnackbarDefaults::MIN_HEIGHT,
            min_width: SnackbarDefaults::MIN_WIDTH,
            max_width: SnackbarDefaults::MAX_WIDTH,
        }
    }
}

pub fn Snackbar(
    message: impl Into<String>,
    action: Option<SnackbarAction>,
    modifier: Modifier,
    config: SnackbarConfig,
    dismissing: bool,
) -> View {
    let msg = message.into();
    let th = theme();
    let bg = config.container_color;
    let fg = config.content_color;
    let action_color = config.action_color;

    let instance_id = remember(unique_component_id);
    let identity = match modifier.key {
        Some(key) => format!("snackbar:key:{key}"),
        None => format!("snackbar:instance:{instance_id}"),
    };
    let scale_target = if dismissing { 0.8 } else { 1.0 };
    let scale = animate_f32_from(
        format!("{identity}:scale"),
        0.8,
        scale_target,
        th.motion.fast_spatial,
    );

    let alpha_target = if dismissing { 0.0 } else { 1.0 };
    let alpha = animate_f32_from(
        format!("{identity}:alpha"),
        0.0,
        alpha_target,
        th.motion.fast_effects,
    );

    let snackbar = Box(Modifier::new()
        .margin(Dp(12.0))
        .scale(scale)
        .alpha(alpha)
        .min_height(config.min_height)
        .max_width(config.max_width)
        .background(bg)
        .shadow(th.elevation.level3, th.elevation.level3 * 0.5)
        .shadow_rounded(config.shape_radius)
        .clip_rounded(config.shape_radius));

    let dismiss_btn = if config.show_dismiss_action {
        let d = config.on_dismiss.clone();
        Some(
            IconButton(
                Icon(Symbol::new("close", '\u{E5CD}')).size(Sp(24.0)),
                move || {
                    if let Some(cb) = &d {
                        cb();
                    }
                },
                IconButtonConfig {
                    colors: IconButtonColors {
                        container_color: Color::TRANSPARENT,
                        content_color: config.dismiss_action_content_color,
                        disabled_container_color: Color::TRANSPARENT,
                        disabled_content_color: config
                            .dismiss_action_content_color
                            .with_alpha_f32(0.38),
                    },
                    container_size: Some(DpSize::new(Dp(48.0), Dp(48.0))),
                    ..Default::default()
                },
            )
            .semantics(
                Semantics::new(Role::Button).with_label(l10n::get(MaterialString::SnackbarDismiss)),
            ),
        )
    } else {
        None
    };

    let rtl = locals::text_direction() == TextDirection::Rtl;
    // Compose pads 16dp on the message side and 8dp on the action side.
    let (pad_start, pad_end) = if rtl {
        (Dp(8.0), Dp(16.0))
    } else {
        (Dp(16.0), Dp(8.0))
    };
    // The two-line layout only applies when there is an action to place.
    let content = if config.action_on_new_line && action.is_some() {
        Column(
            Modifier::new()
                .min_height(Dp(68.0))
                .padding_values(PaddingValues {
                    left: pad_start,
                    right: pad_end,
                    top: Dp(0.0),
                    bottom: Dp(0.0),
                }),
        )
        .child((
            Text(msg)
                .modifier(Modifier::new().padding_values(PaddingValues {
                    left: Dp(0.0),
                    right: Dp(0.0),
                    top: Dp(14.0),
                    bottom: Dp(14.0),
                }))
                .color(fg)
                .size(th.typography.body_medium),
            {
                let mut action_children: Vec<View> = Vec::new();
                if let Some(a) = action {
                    let label = a.label.clone();
                    action_children.push(TextButton(
                        Modifier::new(),
                        move || (a.on_click)(),
                        ButtonConfig {
                            colors: Some(ButtonColors {
                                container_color: Color::TRANSPARENT,
                                content_color: action_color,
                                disabled_container_color: Color::TRANSPARENT,
                                disabled_content_color: action_color.with_alpha_f32(0.38),
                            }),
                            ..Default::default()
                        },
                        || Text(label).size(th.typography.label_large).single_line(),
                    ));
                }
                if let Some(dismiss) = dismiss_btn {
                    action_children.push(dismiss);
                }
                Row(Modifier::new()
                    .fill_max_width()
                    .padding_values(PaddingValues {
                        left: Dp::ZERO,
                        right: Dp::ZERO,
                        top: Dp::ZERO,
                        bottom: Dp(4.0),
                    })
                    .justify_content(repose_core::JustifyContent::END))
                .with_children(action_children)
            },
        ))
    } else {
        Row(Modifier::new()
            .fill_max_width()
            .padding_values(PaddingValues {
                left: pad_start,
                right: pad_end,
                top: Dp(0.0),
                bottom: Dp(0.0),
            })
            .align_items(repose_core::AlignItems::CENTER))
        .child((
            // The message owns the leftover width, so actions keep their
            // intrinsic size and the text wraps instead of pushing them out.
            Box(Modifier::new().weight(1.0)).child(
                Text(msg)
                    .modifier(Modifier::new().padding_values(PaddingValues {
                        left: Dp(0.0),
                        right: Dp(0.0),
                        top: Dp(14.0),
                        bottom: Dp(14.0),
                    }))
                    .color(fg)
                    .size(th.typography.body_medium),
            ),
            action
                .map(|a| {
                    let label = a.label.clone();
                    TextButton(
                        Modifier::new(),
                        move || (a.on_click)(),
                        ButtonConfig {
                            colors: Some(ButtonColors {
                                container_color: Color::TRANSPARENT,
                                content_color: action_color,
                                disabled_container_color: Color::TRANSPARENT,
                                disabled_content_color: action_color.with_alpha_f32(0.38),
                            }),
                            ..Default::default()
                        },
                        || Text(label).size(th.typography.label_large).single_line(),
                    )
                })
                .unwrap_or(Box(Modifier::new())),
            dismiss_btn.unwrap_or(Box(Modifier::new())),
        ))
    };
    let snackbar = snackbar.child(repose_ui::tint_content(content, fg));

    Box(Modifier::new()
        .absolute()
        .offset_bottom(Dp::ZERO)
        .fill_max_width()
        .justify_content(repose_core::JustifyContent::CENTER)
        .then(modifier))
    .child(snackbar)
}

/// Show a standard text snackbar without hand-building a [`SnackbarRequest`].
///
/// The controller owns dismissal (timeout, action tap), so `on_action` only
/// needs the action's own effect. The rendered view uses [`SnackbarConfig::default()`].
pub fn show_simple_snackbar(
    controller: &SnackbarController,
    message: impl Into<String>,
    action_label: Option<String>,
    on_action: Option<Rc<dyn Fn()>>,
    duration_ms: u32,
) {
    let message = message.into();
    let view_message = message.clone();
    let action = action_label.map(|label| {
        let on_click = on_action.unwrap_or_else(|| Rc::new(|| {}));
        let controller = controller.clone();
        SnackbarAction {
            label,
            on_click: Rc::new(move || {
                on_click();
                controller.dismiss();
            }),
        }
    });
    let view_action = action.clone();
    let animation_id = unique_component_id();
    controller.show(SnackbarRequest {
        message,
        action,
        duration_ms,
        on_finished: None,
        builder: Rc::new(move |dismissing| {
            Snackbar(
                view_message.clone(),
                view_action.clone(),
                Modifier::new().key(animation_id),
                SnackbarConfig::default(),
                dismissing,
            )
        }),
    });
}

/// Handle passed to custom snackbar content (Compose `SnackbarData`).
#[derive(Clone)]
pub struct SnackbarData {
    message: String,
    action_label: Option<String>,
    controller: SnackbarController,
}

impl SnackbarData {
    pub fn message(&self) -> &str {
        &self.message
    }

    pub fn action_label(&self) -> Option<&str> {
        self.action_label.as_deref()
    }

    pub fn dismiss(&self) {
        self.controller.dismiss();
    }
}

/// Show a snackbar with caller-drawn content. `content` receives the
/// [`SnackbarData`] handle and whether the snackbar is animating out
/// (Compose's `SnackbarHost(snackbar = ...)` slot).
pub fn show_custom_snackbar(
    controller: &SnackbarController,
    message: impl Into<String>,
    action_label: Option<String>,
    duration: SnackbarDuration,
    content: impl Fn(&SnackbarData, bool) -> View + 'static,
) {
    let message = message.into();
    let data = SnackbarData {
        message: message.clone(),
        action_label: action_label.clone(),
        controller: controller.clone(),
    };
    controller.show(SnackbarRequest {
        message,
        action: None,
        duration_ms: duration.to_millis(),
        on_finished: None,
        builder: Rc::new(move |dismissing| content(&data, dismissing)),
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnackbarDuration {
    Short,
    Long,
    Indefinite,
}

impl SnackbarDuration {
    /// Milliseconds before auto-dismiss. `0` means no timeout (Compose's
    /// `Indefinite` = `Long.MAX_VALUE`).
    pub fn to_millis(self) -> u32 {
        match self {
            SnackbarDuration::Short => 4_000,
            SnackbarDuration::Long => 10_000,
            SnackbarDuration::Indefinite => 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnackbarResult {
    Dismissed,
    ActionPerformed,
}

#[derive(Clone)]
pub struct SnackbarHostState {
    controller: SnackbarController,
}

impl SnackbarHostState {
    pub fn new(controller: &SnackbarController) -> Self {
        Self {
            controller: controller.clone(),
        }
    }

    pub fn ambient() -> Self {
        Self {
            controller: SnackbarController::ambient(),
        }
    }

    pub fn show_snackbar(
        &self,
        message: impl Into<String>,
        action_label: Option<String>,
        duration: SnackbarDuration,
        on_result: Option<Rc<dyn Fn(SnackbarResult)>>,
    ) {
        self.show_snackbar_with_dismiss_action(message, action_label, false, duration, on_result);
    }

    /// [`show_snackbar`](Self::show_snackbar) with Compose's
    /// `withDismissAction`: a close icon is shown next to the action.
    pub fn show_snackbar_with_dismiss_action(
        &self,
        message: impl Into<String>,
        action_label: Option<String>,
        with_dismiss_action: bool,
        duration: SnackbarDuration,
        on_result: Option<Rc<dyn Fn(SnackbarResult)>>,
    ) {
        let config = SnackbarConfig {
            show_dismiss_action: with_dismiss_action,
            on_dismiss: with_dismiss_action.then(|| {
                let controller = self.controller.clone();
                Rc::new(move || controller.dismiss()) as Rc<dyn Fn()>
            }),
            ..Default::default()
        };
        let message = message.into();
        let view_message = message.clone();
        let performed = Rc::new(std::cell::Cell::new(false));
        let action = action_label.map(|label| {
            let controller = self.controller.clone();
            let performed = performed.clone();
            let on_result = on_result.clone();
            SnackbarAction {
                label,
                on_click: Rc::new(move || {
                    performed.set(true);
                    if let Some(cb) = &on_result {
                        cb(SnackbarResult::ActionPerformed);
                    }
                    controller.dismiss();
                }),
            }
        });
        let view_action = action.clone();
        let animation_id = unique_component_id();
        let finished_performed = performed.clone();
        self.controller.show(SnackbarRequest {
            message,
            action,
            duration_ms: duration.to_millis(),
            on_finished: Some(Rc::new(move || {
                if !finished_performed.get()
                    && let Some(cb) = &on_result
                {
                    cb(SnackbarResult::Dismissed);
                }
            })),
            builder: Rc::new(move |dismissing| {
                Snackbar(
                    view_message.clone(),
                    view_action.clone(),
                    Modifier::new().key(animation_id),
                    config.clone(),
                    dismissing,
                )
            }),
        });
    }

    pub fn dismiss(&self) {
        self.controller.dismiss();
    }
}

pub fn SnackbarHost(host_state: &SnackbarHostState, modifier: Modifier) -> View {
    let _ = host_state;
    Box(modifier.semantics(
        Semantics::new(Role::Container)
            .with_live_region(LiveRegion::Polite)
            .with_pane_title(l10n::get(MaterialString::SnackbarPaneTitle)),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_snackbar_duration_mapping() {
        assert_eq!(SnackbarDuration::Short.to_millis(), 4_000);
        assert_eq!(SnackbarDuration::Long.to_millis(), 10_000);
        assert_eq!(SnackbarDuration::Indefinite.to_millis(), 0);
    }

    #[test]
    fn snackbar_animates_in_across_frames() {
        use repose_ui::overlay::{OverlayHandle, SnackbarController, SnackbarRequest};
        use repose_ui_test::{UiTest, scene_fingerprint};
        use std::collections::HashSet;
        use std::rc::Rc;

        let overlay = OverlayHandle::new();
        let controller = SnackbarController::new(overlay.clone());
        let ui = UiTest::new((400, 200), move || {
            overlay.host(
                Modifier::new().fill_max_size(),
                repose_ui::Box(Modifier::new()),
            )
        });
        controller.show(SnackbarRequest {
            message: "hi".into(),
            action: None,
            duration_ms: 60_000,
            on_finished: None,
            builder: Rc::new(|dismissing| {
                Snackbar(
                    "hi",
                    None,
                    Modifier::new(),
                    SnackbarConfig::default(),
                    dismissing,
                )
            }),
        });
        let fingerprints: Vec<u64> = ui
            .advance_frames(6)
            .iter()
            .map(|frame| scene_fingerprint(frame))
            .collect();
        let distinct: HashSet<_> = fingerprints.iter().collect();
        assert!(
            distinct.len() >= 3,
            "snackbar should animate in, fingerprints: {fingerprints:?}"
        );

        controller.dismiss();
        ui.advance_frames(40);
        controller.show(SnackbarRequest {
            message: "again".into(),
            action: None,
            duration_ms: 60_000,
            on_finished: None,
            builder: Rc::new(|dismissing| {
                Snackbar(
                    "again",
                    None,
                    Modifier::new(),
                    SnackbarConfig::default(),
                    dismissing,
                )
            }),
        });
        let second: Vec<u64> = ui
            .advance_frames(4)
            .iter()
            .map(|frame| scene_fingerprint(frame))
            .collect();
        let second_distinct: HashSet<_> = second.iter().collect();
        assert!(
            second_distinct.len() >= 2,
            "second snackbar should animate too, fingerprints: {second:?}"
        );
    }
}
