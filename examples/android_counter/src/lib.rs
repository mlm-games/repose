#![cfg(target_os = "android")]
use repose_core::prelude::*;
use repose_material::material3::{Button, ButtonConfig};
use repose_platform::RenderContext;
use repose_platform::android::{AndroidOptions, run_android_app_with_options};
use repose_ui::*;
use winit::platform::android::activity::AndroidApp;

fn app(_s: &mut Scheduler, _rc: &RenderContext) -> View {
    let count = remember(|| signal(0i32));
    Box(Modifier::new()
        .fill_max_size()
        .background(theme().background))
    .child(
        Column(Modifier::new().padding(Dp(24.0)).fill_max_size()).with_children(vec![
            Spacer().modifier(Modifier::new().weight(1.0)),
            Text(format!("Count: {}", count.get())).modifier(Modifier::new().padding(Dp(12.0))),
            Button(
                Modifier::new().padding(Dp(16.0)),
                {
                    let count = count.clone();
                    move || count.update(|c| *c += 1)
                },
                ButtonConfig::default(),
                || Text("Increment"),
            ),
            Button(
                Modifier::new().padding(Dp(16.0)),
                {
                    let count = count.clone();
                    move || count.update(|c| *c -= 1)
                },
                ButtonConfig::default(),
                || Text("Decrement"),
            ),
            Spacer().modifier(Modifier::new().weight(1.0)),
        ]),
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn android_main(android_app: AndroidApp) {
    rlobkit_app_events::android_log::init(
        env!("CARGO_PKG_NAME"),
        concat!(env!("CARGO_PKG_NAME"), "=trace"),
    );
    let _ = run_android_app_with_options(android_app, app, AndroidOptions::default());
}
