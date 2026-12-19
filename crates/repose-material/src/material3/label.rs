#![allow(non_snake_case)]

use repose_core::*;
use repose_ui::{Box, Column, ViewExt};

/// Small label shown above its content (Compose `Label`).
///
/// The label is laid out in flow above the content rather than floating over
/// it on hover: Repose has no hover state during composition.
pub fn Label(label: View, modifier: Modifier, content: View) -> View {
    Column(modifier.align_items(AlignItems::CENTER)).child((
        Box(Modifier::new().hit_passthrough()).child(label),
        content,
    ))
}
