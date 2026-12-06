#![cfg_attr(
    any(target_os = "android", target_arch = "wasm32"),
    allow(dead_code, unused_imports)
)]

use repose_core::*;
use repose_material::material3::{Button, ButtonConfig};
#[cfg(all(not(target_os = "android"), not(target_arch = "wasm32")))]
use repose_platform::{AppConfig, RenderContext, run_desktop_app_with_config};
use repose_ui::TextStyle;
use repose_ui::anim::{animate_color, animate_f32};
use repose_ui::*;

fn app(s: &mut Scheduler, _rc: &RenderContext) -> View {
    let th = theme();

    let target_color = remember_state_with_key("demo:target_color", || th.primary);
    let target_size = remember_state_with_key("demo:target_size", || 100.0f32);

    let current_color = animate_color(
        "demo:color",
        *target_color.borrow(),
        repose_core::animation::AnimationSpec::default(),
    );
    let current_size = animate_f32(
        "demo:size",
        *target_size.borrow(),
        repose_core::animation::AnimationSpec::fast(),
    );

    let on_color = |target: Color| {
        let state = target_color.clone();
        move || {
            *state.borrow_mut() = target;
            request_frame();
        }
    };

    let on_size = |target: f32| {
        let state = target_size.clone();
        move || {
            *state.borrow_mut() = target;
            request_frame();
        }
    };

    Box(Modifier::new().fill_max_size().background(th.background)).child(
        Column(Modifier::new().padding(Dp(32.0))).child((
            scope!("title", s, [], {
                Text("Animation Demo").modifier(Modifier::new().padding(Dp(12.0)))
            }),
            Box(Modifier::new()
                .size(Dp(current_size), Dp(current_size))
                .background(current_color)
                .border(Dp(2.0), th.on_surface, Dp(8.0))),
            scope!("color_buttons", s, [], {
                Row(Modifier::new().padding(Dp(16.0))).child((
                    Button(
                        Modifier::new(),
                        on_color(th.primary),
                        ButtonConfig::default(),
                        || {
                            Text("🔵 Blue")
                                .modifier(Modifier::new().padding(Dp(8.0)).align_self_center())
                        },
                    ),
                    Button(
                        Modifier::new(),
                        on_color(th.secondary),
                        ButtonConfig::default(),
                        || {
                            Text("🟢 Green")
                                .modifier(Modifier::new().padding(Dp(8.0)).align_self_center())
                        },
                    ),
                    Button(
                        Modifier::new(),
                        on_color(th.error),
                        ButtonConfig::default(),
                        || {
                            Text("🔴 Red")
                                .modifier(Modifier::new().padding(Dp(8.0)).align_self_center())
                        },
                    ),
                ))
            }),
            scope!("size_buttons", s, [], {
                Row(Modifier::new().padding(Dp(8.0))).child((
                    Button(
                        Modifier::new(),
                        on_size(80.0),
                        ButtonConfig::default(),
                        || {
                            Text("Small")
                                .modifier(Modifier::new().padding(Dp(8.0)).align_self_center())
                        },
                    ),
                    Button(
                        Modifier::new(),
                        on_size(150.0),
                        ButtonConfig::default(),
                        || {
                            Text("Medium")
                                .modifier(Modifier::new().padding(Dp(8.0)).align_self_center())
                        },
                    ),
                    Button(
                        Modifier::new(),
                        on_size(220.0),
                        ButtonConfig::default(),
                        || {
                            Text("Large")
                                .modifier(Modifier::new().padding(Dp(8.0)).align_self_center())
                        },
                    ),
                ))
            }),
            Text(if repose_core::animation_driver::is_active() {
                "🎬 Animating..."
            } else {
                "✓ Idle"
            })
            .size(Sp(64.0))
            .color(th.on_surface_variant)
            .modifier(Modifier::new().padding(Dp(12.0))),
        )),
    )
}

#[cfg(all(not(target_os = "android"), not(target_arch = "wasm32")))]
fn main() -> anyhow::Result<()> {
    env_logger::init();
    log::info!("Starting Animation Demo");
    run_desktop_app_with_config(app, AppConfig::default())
}

#[cfg(any(target_os = "android", target_arch = "wasm32"))]
fn main() {}
