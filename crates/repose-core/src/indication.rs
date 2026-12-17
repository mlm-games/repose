use crate::{InteractionSource, Px, Rect, Scene};

/// Marker trait for indication implementations.
pub trait Indication: std::fmt::Debug {}

/// Factory that creates a drawable indication node bound to an interaction source.
pub trait IndicationNodeFactory: Indication {
    /// Build the draw node for one host. `view_id` identifies the node the
    /// indication is attached to: state that must not be shared (ripple
    /// pools, layer alphas) keys off it, because a single interaction source
    /// can drive several hosts at once.
    fn create(
        &self,
        interaction_source: &InteractionSource,
        view_id: u64,
    ) -> Box<dyn IndicationDrawNode>;

    /// Re-resolve composition-scoped state (theme locals) at the point the
    /// indication is attached. `LocalIndication` is provided once at the theme
    /// root, but a ripple must see the locals of the subtree that uses it.
    fn resolve_in_composition(&self) -> Option<std::rc::Rc<dyn IndicationNodeFactory>> {
        None
    }
}

/// A drawable indication node. The layout engine calls `draw()` during the paint
/// pass to emit scene nodes for visual feedback (ripple, overlay, focus ring).
pub trait IndicationDrawNode {
    /// Draw the indication into `scene` at the given `rect` (in physical pixels).
    /// `radius` is the component's corner radii in [`Px`] for shape-matched overlays.
    /// `alpha` is the accumulated compositing alpha from ancestor modifiers.
    fn draw(&self, scene: &mut Scene, rect: Rect, radius: [Px; 4], alpha: f32);
}
