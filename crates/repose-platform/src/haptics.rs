use repose_core::haptics::HapticFeedbackType;

/// Install the platform's tactile feedback into the ambient handler. Called
/// by each runner before the UI loop starts.
pub fn install() {
    let _ = repose_core::haptics::try_set_handler(perform);
}

fn perform(kind: HapticFeedbackType) {
    #[cfg(target_os = "android")]
    {
        let (millis, amplitude) = android_pattern(kind);
        use jni::objects::JValue;
        use jni::{jni_sig, jni_str};
        let result = jni_min_helper::jni_with_env(|env| {
            env.call_static_method(
                jni_str!("rust/rlobkit/RlobKitMainActivity"),
                jni_str!("rumble"),
                jni_sig!("(JI)V"),
                &[JValue::Long(millis), JValue::Int(amplitude)],
            )?;
            env.exception_catch()?;
            Ok(())
        });
        if let Err(error) = result {
            log::debug!("repose_platform::android: haptic skipped: {error}");
        }
    }
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(window) = web_sys::window() {
            let _ = window.navigator().vibrate_with_duration(web_millis(kind));
        }
    }
    #[cfg(all(not(target_os = "android"), not(target_arch = "wasm32")))]
    {
        let _ = kind;
    }
}

#[cfg(target_os = "android")]
fn android_pattern(kind: HapticFeedbackType) -> (i64, i32) {
    match kind {
        HapticFeedbackType::LongPress => (16, 90),
        HapticFeedbackType::TextHandleMove => (6, 40),
        HapticFeedbackType::Confirm => (10, 120),
        HapticFeedbackType::Reject => (20, 160),
        HapticFeedbackType::ToggleOn => (8, 80),
        HapticFeedbackType::ToggleOff => (8, 50),
        HapticFeedbackType::SegmentTick => (4, 40),
        HapticFeedbackType::GestureThreshold => (8, 70),
    }
}

#[cfg(target_arch = "wasm32")]
fn web_millis(kind: HapticFeedbackType) -> u32 {
    match kind {
        HapticFeedbackType::LongPress => 16,
        HapticFeedbackType::TextHandleMove => 6,
        HapticFeedbackType::Confirm => 10,
        HapticFeedbackType::Reject => 20,
        HapticFeedbackType::ToggleOn | HapticFeedbackType::ToggleOff => 8,
        HapticFeedbackType::SegmentTick => 4,
        HapticFeedbackType::GestureThreshold => 8,
    }
}
