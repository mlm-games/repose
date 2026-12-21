use std::sync::Mutex;

/// Tactile feedback kinds, mirroring Compose's `HapticFeedbackType` plus the
/// Material gesture set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum HapticFeedbackType {
    #[default]
    LongPress,
    TextHandleMove,
    Confirm,
    Reject,
    ToggleOn,
    ToggleOff,
    SegmentTick,
    GestureThreshold,
}

type Handler = Box<dyn Fn(HapticFeedbackType) + Send + Sync>;

static HANDLER: Mutex<Option<Handler>> = Mutex::new(None);

/// Install the platform's tactile feedback. Called once by the platform
/// runner; without it [`perform`] is a no-op.
pub fn set_handler(handler: impl Fn(HapticFeedbackType) + Send + Sync + 'static) {
    *HANDLER.lock().unwrap_or_else(|error| error.into_inner()) = Some(Box::new(handler));
}

/// Perform a tactile feedback if the platform provides it.
pub fn perform(kind: HapticFeedbackType) {
    let handler = HANDLER.lock().unwrap_or_else(|error| error.into_inner());
    if let Some(handler) = handler.as_ref() {
        handler(kind);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn perform_reaches_the_installed_handler() {
        let seen = Arc::new(AtomicUsize::new(0));
        let counter = seen.clone();
        set_handler(move |_| {
            counter.fetch_add(1, Ordering::SeqCst);
        });
        perform(HapticFeedbackType::Confirm);
        assert_eq!(seen.load(Ordering::SeqCst), 1);
    }
}
