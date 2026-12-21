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

type Handler = std::sync::Arc<dyn Fn(HapticFeedbackType) + Send + Sync>;

static HANDLER: Mutex<Option<Handler>> = Mutex::new(None);

/// Install the platform's tactile feedback. Called once by the platform
/// runner; without it [`perform`] is a no-op.
pub fn set_handler(handler: impl Fn(HapticFeedbackType) + Send + Sync + 'static) {
    *HANDLER.lock().unwrap_or_else(|error| error.into_inner()) = Some(std::sync::Arc::new(handler));
}

/// Install a handler only when the app has not set one already.
pub fn try_set_handler(handler: impl Fn(HapticFeedbackType) + Send + Sync + 'static) -> bool {
    let mut slot = HANDLER.lock().unwrap_or_else(|error| error.into_inner());
    if slot.is_some() {
        return false;
    }
    *slot = Some(std::sync::Arc::new(handler));
    true
}

/// Perform a tactile feedback if the platform provides it.
pub fn perform(kind: HapticFeedbackType) {
    // Clone the handler out: it runs without the lock so it may re-enter.
    let handler = HANDLER
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    if let Some(handler) = handler {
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
