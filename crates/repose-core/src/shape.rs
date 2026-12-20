//! Compose-style shapes and their resolution against a layout [`Rect`].
//!
//! A [`Shape`] is authored in density-independent pixels (or as a relative
//! percentage) and is resolved once layout has produced a px-space [`Rect`].
//! The resolved form, [`ResolvedShape`], is what the paint layer consumes.

use std::sync::Arc;

use crate::geometry::Rect;
use crate::units::{Dp, Px};

/// Corner radii order used by [`ResolvedShape::Rect`] and [`Shape::Rounded`]:
/// `[top_left, top_right, bottom_right, bottom_left]` (CSS order).
pub type CornerRadii = [Dp; 4];

/// A single command of a [`ShapePath`], in Dp-local coordinates relative to the
/// element's top-left corner. The paint layer converts these to px with the
/// ambient density and adds the resolved offset.
#[derive(Clone, Debug, PartialEq)]
pub enum PathCommand {
    /// Start a new subpath at `(x, y)`.
    MoveTo(Dp, Dp),
    /// Append a straight line to `(x, y)`.
    LineTo(Dp, Dp),
    /// Append a cubic Bezier with control points `c1`, `c2` and endpoint `end`.
    CubicTo {
        c1: (Dp, Dp),
        c2: (Dp, Dp),
        end: (Dp, Dp),
    },
    /// Close the current subpath back to its starting point.
    Close,
}

/// An arbitrary shape described by path commands in Dp-local space.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShapePath {
    pub commands: Vec<PathCommand>,
}

impl ShapePath {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn move_to(mut self, x: Dp, y: Dp) -> Self {
        self.commands.push(PathCommand::MoveTo(x, y));
        self
    }

    pub fn line_to(mut self, x: Dp, y: Dp) -> Self {
        self.commands.push(PathCommand::LineTo(x, y));
        self
    }

    pub fn cubic_to(mut self, c1: (Dp, Dp), c2: (Dp, Dp), end: (Dp, Dp)) -> Self {
        self.commands.push(PathCommand::CubicTo { c1, c2, end });
        self
    }

    pub fn close(mut self) -> Self {
        self.commands.push(PathCommand::Close);
        self
    }
}

/// A Compose-style shape.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Shape {
    /// A sharp-cornered rectangle filling the bounds.
    #[default]
    Rectangle,
    /// A rectangle with independent per-corner radii, in [`Dp`].
    Rounded { radii: CornerRadii },
    /// A rounded shape whose radius is `percent / 100` of half the rect's
    /// smaller side (0 = sharp rectangle, 100 = same radius as [`Shape::Circle`]).
    /// The value is clamped to `0.0..=100.0`.
    Percent(f32),
    /// A circle/ellipse inscribed in the bounds (Compose's `CircleShape`).
    Circle,
    /// An arbitrary path in Dp-local coordinates, offset to the rect origin.
    Path(Arc<ShapePath>),
}

impl Shape {
    /// Uniform-radius rounded rectangle.
    pub fn rounded(radius: Dp) -> Self {
        Shape::Rounded { radii: [radius; 4] }
    }

    /// Arbitrary path shape.
    pub fn path(path: ShapePath) -> Self {
        Shape::Path(Arc::new(path))
    }

    /// Interpolate from this shape toward `other` by `fraction`, resolved
    /// against `rect` (Compose `Morph`).
    ///
    /// Rectangle-like shapes interpolate their corner radii, an ellipse counts
    /// as a rectangle with fully rounded corners, and paths interpolate
    /// command by command when both share the same structure. Shapes that
    /// cannot be paired fall back to the nearer one.
    pub fn resolve_morph(&self, other: &Shape, fraction: f32, rect: Rect) -> ResolvedShape {
        let f = fraction.clamp(0.0, 1.0);
        let lerp = |x: f32, y: f32| x + (y - x) * f;
        let lerp_px = |x: Px, y: Px| Px(lerp(x.0, y.0));
        let half_min = [Px(rect.w.min(rect.h) * 0.5); 4];
        let lerp_radii = |from: [Px; 4], to: [Px; 4]| {
            let mut out = [Px::ZERO; 4];
            for (slot, (a, b)) in out.iter_mut().zip(from.into_iter().zip(to)) {
                *slot = lerp_px(a, b);
            }
            out
        };
        let a = self.resolve(rect);
        let b = other.resolve(rect);
        match (a, b) {
            (ResolvedShape::Rect(from), ResolvedShape::Rect(to)) => {
                ResolvedShape::Rect(lerp_radii(from, to))
            }
            (ResolvedShape::Ellipse, ResolvedShape::Ellipse) => ResolvedShape::Ellipse,
            (ResolvedShape::Ellipse, ResolvedShape::Rect(to)) => {
                ResolvedShape::Rect(lerp_radii(half_min, to))
            }
            (ResolvedShape::Rect(from), ResolvedShape::Ellipse) => {
                ResolvedShape::Rect(lerp_radii(from, half_min))
            }
            (
                ResolvedShape::Path { path: from, offset },
                ResolvedShape::Path {
                    path: to,
                    offset: _,
                },
            ) => match morph_paths(&from, &to, f) {
                Some(path) => ResolvedShape::Path {
                    path: Arc::new(path),
                    offset,
                },
                None if f < 0.5 => ResolvedShape::Path { path: from, offset },
                None => ResolvedShape::Path { path: to, offset },
            },
            (a, b) => {
                if f < 0.5 {
                    a
                } else {
                    b
                }
            }
        }
    }

    /// Resolve this shape against a px-space layout rect.
    pub fn resolve(&self, rect: Rect) -> ResolvedShape {
        match self {
            Shape::Rectangle => ResolvedShape::Rect([Px::ZERO; 4]),
            Shape::Rounded { radii } => {
                // Like Compose's CornerBasedShape, keep the corners inside the
                // bounds: a radius past half the smaller side inverts the SDF.
                let limit = (rect.w.min(rect.h) * 0.5).max(0.0);
                let mut out = [Px::ZERO; 4];
                for (slot, radius) in out.iter_mut().zip(radii) {
                    *slot = Px(radius.to_px().0.max(0.0).min(limit));
                }
                ResolvedShape::Rect(out)
            }
            Shape::Percent(percent) => {
                let half_min = (rect.w.min(rect.h) * 0.5).max(0.0);
                let radius = Px(half_min * (percent.clamp(0.0, 100.0) / 100.0));
                ResolvedShape::Rect([radius; 4])
            }
            Shape::Circle => ResolvedShape::Ellipse,
            Shape::Path(path) => ResolvedShape::Path {
                path: path.clone(),
                offset: (Px(rect.x), Px(rect.y)),
            },
        }
    }
}

/// Interpolate two same-structured paths; `None` when the commands differ.
fn morph_paths(a: &ShapePath, b: &ShapePath, f: f32) -> Option<ShapePath> {
    if a.commands.len() != b.commands.len() {
        return None;
    }
    let lerp = |x: Dp, y: Dp| Dp(x.0 + (y.0 - x.0) * f);
    let lerp_point = |p: (Dp, Dp), q: (Dp, Dp)| (lerp(p.0, q.0), lerp(p.1, q.1));
    let mut out = ShapePath::new();
    for (from, to) in a.commands.iter().zip(b.commands.iter()) {
        out = match (from, to) {
            (PathCommand::MoveTo(x1, y1), PathCommand::MoveTo(x2, y2)) => {
                out.move_to(lerp(*x1, *x2), lerp(*y1, *y2))
            }
            (PathCommand::LineTo(x1, y1), PathCommand::LineTo(x2, y2)) => {
                out.line_to(lerp(*x1, *x2), lerp(*y1, *y2))
            }
            (
                PathCommand::CubicTo { c1, c2, end },
                PathCommand::CubicTo {
                    c1: d1,
                    c2: d2,
                    end: d3,
                },
            ) => out.cubic_to(
                lerp_point(*c1, *d1),
                lerp_point(*c2, *d2),
                lerp_point(*end, *d3),
            ),
            (PathCommand::Close, PathCommand::Close) => out.close(),
            _ => return None,
        };
    }
    Some(out)
}

/// A [`Shape`] resolved to px-space against a concrete layout [`Rect`].
#[derive(Clone, Debug, PartialEq)]
pub enum ResolvedShape {
    /// Corner radii in px, ordered `[top_left, top_right, bottom_right,
    /// bottom_left]`. Zero radii mean a sharp rectangle.
    Rect([Px; 4]),
    /// An ellipse inscribed in the scene node's rect.
    Ellipse,
    /// A Dp-local path plus its px-space translation (the rect's origin).
    Path {
        path: Arc<ShapePath>,
        offset: (Px, Px),
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn morphing_interpolates_corner_radii() {
        let rect = Rect {
            x: 0.0,
            y: 0.0,
            w: 40.0,
            h: 20.0,
        };
        let mid = Shape::rounded(Dp(4.0)).resolve_morph(&Shape::rounded(Dp(8.0)), 0.5, rect);
        assert_eq!(mid, ResolvedShape::Rect([Px(6.0); 4]));
        // An ellipse is a rectangle with fully rounded corners.
        let half = Shape::Circle.resolve_morph(&Shape::Rectangle, 0.5, rect);
        assert_eq!(half, ResolvedShape::Rect([Px(5.0); 4]));
        let same = Shape::Percent(40.0).resolve_morph(&Shape::Percent(40.0), 0.9, rect);
        assert_eq!(same, Shape::Percent(40.0).resolve(rect));
    }

    #[test]
    fn morphing_paths_interpolates_their_points() {
        let from = Shape::path(
            ShapePath::new()
                .move_to(Dp(0.0), Dp(0.0))
                .line_to(Dp(10.0), Dp(0.0))
                .close(),
        );
        let to = Shape::path(
            ShapePath::new()
                .move_to(Dp(0.0), Dp(10.0))
                .line_to(Dp(20.0), Dp(0.0))
                .close(),
        );
        let ResolvedShape::Path { path, .. } = from.resolve_morph(&to, 0.5, Rect::default()) else {
            panic!("paths morph");
        };
        assert_eq!(
            path.commands,
            vec![
                PathCommand::MoveTo(Dp(0.0), Dp(5.0)),
                PathCommand::LineTo(Dp(15.0), Dp(0.0)),
                PathCommand::Close,
            ]
        );
    }

    #[test]
    fn rounded_corners_stay_inside_the_bounds() {
        let rect = Rect {
            x: 0.0,
            y: 0.0,
            w: 100.0,
            h: 40.0,
        };
        let shape = Shape::rounded(Dp(28.0));
        let ResolvedShape::Rect(radii) = shape.resolve(rect) else {
            panic!("rounded resolves to radii");
        };
        assert_eq!(radii, [Px(20.0); 4], "capped at half the shorter side");
        let small = Shape::rounded(Dp(12.0)).resolve(rect);
        assert_eq!(small, ResolvedShape::Rect([Px(12.0); 4]));
    }
}
