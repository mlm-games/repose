#![allow(non_snake_case)]

//! Rounded polygon shapes behind the M3 Expressive `MaterialShapes` set
//! (Compose's `graphics-shapes` `RoundedPolygon`). A polygon is a list of
//! vertices with a corner rounding each; the path is generated as cubic
//! Beziers exactly like Compose's `RoundedCorner.getCubics`.

use std::f32::consts::PI;

use repose_core::*;

const EPS: f32 = 1e-6;

/// Compose `CornerRounding`: the corner radius (in polygon units) and how
/// much the corner is smoothed beyond the circular arc (0..1).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CornerRounding {
    pub radius: f32,
    pub smoothing: f32,
}

impl CornerRounding {
    pub const UNROUNDED: Self = Self {
        radius: 0.0,
        smoothing: 0.0,
    };

    pub const fn new(radius: f32) -> Self {
        Self {
            radius,
            smoothing: 0.0,
        }
    }

    pub const fn smoothed(radius: f32, smoothing: f32) -> Self {
        Self { radius, smoothing }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cubic {
    pub p0: (f32, f32),
    pub c0: (f32, f32),
    pub c1: (f32, f32),
    pub p1: (f32, f32),
}

impl Cubic {
    pub(super) fn straight_line(p0: (f32, f32), p1: (f32, f32)) -> Self {
        Self {
            p0,
            c0: lerp(p0, p1, 1.0 / 3.0),
            c1: lerp(p0, p1, 2.0 / 3.0),
            p1,
        }
    }

    pub(super) fn reverse(self) -> Self {
        Self {
            p0: self.p1,
            c0: self.c1,
            c1: self.c0,
            p1: self.p0,
        }
    }

    pub(super) fn circular_arc(center: (f32, f32), p0: (f32, f32), p1: (f32, f32)) -> Self {
        let p0d = normalize((p0.0 - center.0, p0.1 - center.1)).unwrap_or((1.0, 0.0));
        let p1d = normalize((p1.0 - center.0, p1.1 - center.1)).unwrap_or((1.0, 0.0));
        let rotated_p0 = rotate90(p0d);
        let rotated_p1 = rotate90(p1d);
        let clockwise = dot(rotated_p0, (p1.0 - center.0, p1.1 - center.1)) >= 0.0;
        let cosa = dot(p0d, p1d).clamp(-1.0, 1.0);
        if cosa > 0.999 {
            return Self::straight_line(p0, p1);
        }
        let k = dist(p0.0 - center.0, p0.1 - center.1) * 4.0 / 3.0
            * ((2.0 * (1.0 - cosa)).sqrt() - (1.0 - cosa * cosa).sqrt())
            / (1.0 - cosa)
            * if clockwise { 1.0 } else { -1.0 };
        Self {
            p0,
            c0: (p0.0 + rotated_p0.0 * k, p0.1 + rotated_p0.1 * k),
            c1: (p1.0 - rotated_p1.0 * k, p1.1 - rotated_p1.1 * k),
            p1,
        }
    }
}

fn dist(x: f32, y: f32) -> f32 {
    (x * x + y * y).sqrt()
}

fn dot(a: (f32, f32), b: (f32, f32)) -> f32 {
    a.0 * b.0 + a.1 * b.1
}

fn rotate90(v: (f32, f32)) -> (f32, f32) {
    (-v.1, v.0)
}

fn normalize(v: (f32, f32)) -> Option<(f32, f32)> {
    let d = dist(v.0, v.1);
    (d > EPS).then(|| (v.0 / d, v.1 / d))
}

fn lerp(a: (f32, f32), b: (f32, f32), t: f32) -> (f32, f32) {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

fn line_intersection(
    p0: (f32, f32),
    d0: (f32, f32),
    p1: (f32, f32),
    d1: (f32, f32),
) -> Option<(f32, f32)> {
    let rotated_d1 = rotate90(d1);
    let den = dot(d0, rotated_d1);
    if den.abs() < EPS {
        return None;
    }
    let num = dot((p1.0 - p0.0, p1.1 - p0.1), rotated_d1);
    if den.abs() < EPS * num.abs() {
        return None;
    }
    let k = num / den;
    Some((p0.0 + d0.0 * k, p0.1 + d0.1 * k))
}

struct Corner {
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    d1: (f32, f32),
    d2: (f32, f32),
    corner_radius: f32,
    smoothing: f32,
    expected_round_cut: f32,
}

impl Corner {
    fn new(p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), rounding: CornerRounding) -> Self {
        let v01 = (p0.0 - p1.0, p0.1 - p1.1);
        let v21 = (p2.0 - p1.0, p2.1 - p1.1);
        let d01 = dist(v01.0, v01.1);
        let d21 = dist(v21.0, v21.1);
        if d01 > 0.0 && d21 > 0.0 {
            let d1 = (v01.0 / d01, v01.1 / d01);
            let d2 = (v21.0 / d21, v21.1 / d21);
            let cos_angle = dot(d1, d2);
            let sin_angle = (1.0 - cos_angle * cos_angle).max(0.0).sqrt();
            let expected_round_cut = if sin_angle > 1e-3 {
                rounding.radius * (cos_angle + 1.0) / sin_angle
            } else {
                0.0
            };
            Self {
                p0,
                p1,
                p2,
                d1,
                d2,
                corner_radius: rounding.radius,
                smoothing: rounding.smoothing,
                expected_round_cut,
            }
        } else {
            Self {
                p0,
                p1,
                p2,
                d1: (0.0, 0.0),
                d2: (0.0, 0.0),
                corner_radius: 0.0,
                smoothing: 0.0,
                expected_round_cut: 0.0,
            }
        }
    }

    fn expected_cut(&self) -> f32 {
        (1.0 + self.smoothing) * self.expected_round_cut
    }

    fn actual_smoothing_value(&self, allowed_cut: f32) -> f32 {
        let expected_cut = self.expected_cut();
        if allowed_cut > expected_cut {
            self.smoothing
        } else if allowed_cut > self.expected_round_cut {
            self.smoothing * (allowed_cut - self.expected_round_cut)
                / (expected_cut - self.expected_round_cut)
        } else {
            0.0
        }
    }

    fn compute_flanking_curve(
        &self,
        actual_round_cut: f32,
        actual_smoothing: f32,
        side_start: (f32, f32),
        circle_segment_intersection: (f32, f32),
        other_circle_segment_intersection: (f32, f32),
        circle_center: (f32, f32),
        actual_r: f32,
    ) -> Cubic {
        let corner = self.p1;
        let side_direction =
            normalize((side_start.0 - corner.0, side_start.1 - corner.1)).unwrap_or((0.0, 0.0));
        let curve_start = (
            corner.0 + side_direction.0 * actual_round_cut * (1.0 + actual_smoothing),
            corner.1 + side_direction.1 * actual_round_cut * (1.0 + actual_smoothing),
        );
        let p = lerp(
            circle_segment_intersection,
            (
                (circle_segment_intersection.0 + other_circle_segment_intersection.0) * 0.5,
                (circle_segment_intersection.1 + other_circle_segment_intersection.1) * 0.5,
            ),
            actual_smoothing,
        );
        let curve_end_dir =
            normalize((p.0 - circle_center.0, p.1 - circle_center.1)).unwrap_or((1.0, 0.0));
        let curve_end = (
            circle_center.0 + curve_end_dir.0 * actual_r,
            circle_center.1 + curve_end_dir.1 * actual_r,
        );
        let circle_tangent =
            rotate90((curve_end.0 - circle_center.0, curve_end.1 - circle_center.1));
        let anchor_end = line_intersection(side_start, side_direction, curve_end, circle_tangent)
            .unwrap_or(circle_segment_intersection);
        let anchor_start = (
            (curve_start.0 + anchor_end.0 * 2.0) / 3.0,
            (curve_start.1 + anchor_end.1 * 2.0) / 3.0,
        );
        Cubic {
            p0: curve_start,
            c0: anchor_start,
            c1: anchor_end,
            p1: curve_end,
        }
    }

    fn cubics(&self, allowed_cut0: f32, allowed_cut1: f32) -> [Cubic; 3] {
        let allowed_cut = allowed_cut0.min(allowed_cut1);
        if self.expected_round_cut < EPS || allowed_cut < EPS || self.corner_radius < EPS {
            return [
                Cubic::straight_line(self.p1, self.p1),
                Cubic::straight_line(self.p1, self.p1),
                Cubic::straight_line(self.p1, self.p1),
            ];
        }
        let actual_round_cut = allowed_cut.min(self.expected_round_cut);
        let actual_smoothing0 = self.actual_smoothing_value(allowed_cut0);
        let actual_smoothing1 = self.actual_smoothing_value(allowed_cut1);
        let actual_r = self.corner_radius * actual_round_cut / self.expected_round_cut;
        let center_distance = (actual_r * actual_r + actual_round_cut * actual_round_cut).sqrt();
        let center_dir = normalize(((self.d1.0 + self.d2.0) * 0.5, (self.d1.1 + self.d2.1) * 0.5))
            .unwrap_or((0.0, 0.0));
        let center = (
            self.p1.0 + center_dir.0 * center_distance,
            self.p1.1 + center_dir.1 * center_distance,
        );
        let circle_intersection0 = (
            self.p1.0 + self.d1.0 * actual_round_cut,
            self.p1.1 + self.d1.1 * actual_round_cut,
        );
        let circle_intersection2 = (
            self.p1.0 + self.d2.0 * actual_round_cut,
            self.p1.1 + self.d2.1 * actual_round_cut,
        );
        let flanking0 = self.compute_flanking_curve(
            actual_round_cut,
            actual_smoothing0,
            self.p0,
            circle_intersection0,
            circle_intersection2,
            center,
            actual_r,
        );
        let flanking2 = self
            .compute_flanking_curve(
                actual_round_cut,
                actual_smoothing1,
                self.p2,
                circle_intersection2,
                circle_intersection0,
                center,
                actual_r,
            )
            .reverse();
        [
            flanking0,
            Cubic::circular_arc(center, flanking0.p1, flanking2.p0),
            flanking2,
        ]
    }
}

/// A closed polygon with rounded corners (Compose `RoundedPolygon`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RoundedPolygon {
    vertices: Vec<(f32, f32)>,
    roundings: Vec<CornerRounding>,
    /// Affine `[a, b, c, d, e, f]` applied to the generated outline.
    transform: Option<[f64; 6]>,
}

impl RoundedPolygon {
    pub fn new(vertices: Vec<(f32, f32)>, rounding: CornerRounding) -> Self {
        let roundings = vec![rounding; vertices.len()];
        Self {
            vertices,
            roundings,
            transform: None,
        }
    }

    pub fn with_roundings(vertices: Vec<(f32, f32)>, roundings: Vec<CornerRounding>) -> Self {
        assert_eq!(vertices.len(), roundings.len());
        Self {
            vertices,
            roundings,
            transform: None,
        }
    }

    pub fn polygon(num_vertices: usize, rounding: CornerRounding) -> Self {
        let vertices = (0..num_vertices)
            .map(|i| {
                let angle = 2.0 * PI * i as f32 / num_vertices as f32;
                (angle.cos(), angle.sin())
            })
            .collect();
        Self::new(vertices, rounding)
    }

    pub fn circle(num_vertices: usize) -> Self {
        let theta = PI / num_vertices as f32;
        let polygon_radius = 1.0 / theta.cos();
        let vertices = (0..num_vertices)
            .map(|i| {
                let angle = 2.0 * PI * i as f32 / num_vertices as f32;
                (polygon_radius * angle.cos(), polygon_radius * angle.sin())
            })
            .collect();
        Self::new(vertices, CornerRounding::new(1.0))
    }

    pub fn rectangle(width: f32, height: f32, rounding: CornerRounding) -> Self {
        let (left, top, right, bottom) = (-width / 2.0, -height / 2.0, width / 2.0, height / 2.0);
        Self::new(
            vec![(right, bottom), (left, bottom), (left, top), (right, top)],
            rounding,
        )
    }

    pub fn star(
        num_vertices_per_radius: usize,
        radius: f32,
        inner_radius: f32,
        rounding: CornerRounding,
        inner_rounding: Option<CornerRounding>,
    ) -> Self {
        let mut vertices = Vec::with_capacity(num_vertices_per_radius * 2);
        let mut roundings = Vec::with_capacity(num_vertices_per_radius * 2);
        for i in 0..num_vertices_per_radius {
            let outer_angle = 2.0 * PI * i as f32 / num_vertices_per_radius as f32;
            let inner_angle = outer_angle + PI / num_vertices_per_radius as f32;
            vertices.push((radius * outer_angle.cos(), radius * outer_angle.sin()));
            roundings.push(rounding);
            vertices.push((
                inner_radius * inner_angle.cos(),
                inner_radius * inner_angle.sin(),
            ));
            roundings.push(inner_rounding.unwrap_or(rounding));
        }
        Self::with_roundings(vertices, roundings)
    }

    /// Every corner's cubic Beziers, in outline order.
    pub fn cubics(&self) -> Vec<Cubic> {
        let n = self.vertices.len();
        if n < 3 {
            return Vec::new();
        }
        let corners: Vec<Corner> = (0..n)
            .map(|i| {
                Corner::new(
                    self.vertices[(i + n - 1) % n],
                    self.vertices[i],
                    self.vertices[(i + 1) % n],
                    self.roundings[i],
                )
            })
            .collect();
        let mut cut_adjusts = Vec::with_capacity(n);
        for ix in 0..n {
            let expected_round_cut =
                corners[ix].expected_round_cut + corners[(ix + 1) % n].expected_round_cut;
            let expected_cut = corners[ix].expected_cut() + corners[(ix + 1) % n].expected_cut();
            let side_size = dist(
                self.vertices[ix].0 - self.vertices[(ix + 1) % n].0,
                self.vertices[ix].1 - self.vertices[(ix + 1) % n].1,
            );
            if expected_round_cut > side_size {
                cut_adjusts.push((side_size / expected_round_cut, 0.0));
            } else if expected_cut > side_size {
                cut_adjusts.push((
                    1.0,
                    (side_size - expected_round_cut) / (expected_cut - expected_round_cut),
                ));
            } else {
                cut_adjusts.push((1.0, 1.0));
            }
        }
        let mut corner_cubics = Vec::with_capacity(n);
        for i in 0..n {
            let mut allowed_cuts = [0.0f32; 2];
            for delta in 0..2 {
                let (round_cut_ratio, cut_ratio) = cut_adjusts[(i + n - 1 + delta) % n];
                allowed_cuts[delta] = corners[i].expected_round_cut * round_cut_ratio
                    + (corners[i].expected_cut() - corners[i].expected_round_cut) * cut_ratio;
            }
            corner_cubics.push(corners[i].cubics(allowed_cuts[0], allowed_cuts[1]));
        }
        let mut result = Vec::with_capacity(n * 4);
        for i in 0..n {
            result.extend(corner_cubics[i]);
            let next_start = corner_cubics[(i + 1) % n][0].p0;
            let end = corner_cubics[i][2].p1;
            result.push(Cubic::straight_line(end, next_start));
        }
        if let Some(matrix) = self.transform {
            let map = |p: (f32, f32)| {
                (
                    (matrix[0] * p.0 as f64 + matrix[1] * p.1 as f64 + matrix[4]) as f32,
                    (matrix[2] * p.0 as f64 + matrix[3] * p.1 as f64 + matrix[5]) as f32,
                )
            };
            for c in &mut result {
                c.p0 = map(c.p0);
                c.c0 = map(c.c0);
                c.c1 = map(c.c1);
                c.p1 = map(c.p1);
            }
        }
        result
    }

    /// Axis-aligned bounds of the outline (control-point hull, which is what
    /// Compose's approximate bounds use too).
    pub fn bounds(&self) -> (f32, f32, f32, f32) {
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for c in self.cubics() {
            for p in [c.p0, c.c0, c.c1, c.p1] {
                min_x = min_x.min(p.0);
                min_y = min_y.min(p.1);
                max_x = max_x.max(p.0);
                max_y = max_y.max(p.1);
            }
        }
        (min_x, min_y, max_x, max_y)
    }

    /// Compose an affine transform (applied after any earlier one) onto the
    /// generated outline, so arcs stay exact under non-uniform scales.
    pub fn transformed(mut self, matrix: [f64; 6]) -> Self {
        self.transform = Some(match self.transform {
            Some(inner) => compose_transforms(matrix, inner),
            None => matrix,
        });
        self
    }

    /// Move and uniformly scale the shape into the unit square, centered when
    /// the bounds are not square (Compose `normalized`).
    pub fn normalized(self) -> Self {
        let (min_x, min_y, max_x, max_y) = self.bounds();
        let width = max_x - min_x;
        let height = max_y - min_y;
        let side = width.max(height).max(EPS);
        let offset_x = (side - width) / 2.0 - min_x;
        let offset_y = (side - height) / 2.0 - min_y;
        let scale = 1.0 / side;
        self.transformed([
            scale as f64,
            0.0,
            0.0,
            scale as f64,
            (offset_x * scale) as f64,
            (offset_y * scale) as f64,
        ])
    }

    /// The outline as a Repose path in Dp-local coordinates.
    pub fn to_shape_path(&self) -> ShapePath {
        cubic_path(self.cubics())
    }

    /// The outline as a Repose [`Shape`].
    pub fn to_shape(&self) -> Shape {
        Shape::path(self.to_shape_path())
    }

    pub(super) fn convex(&self, i: usize) -> bool {
        let n = self.vertices.len();
        let a = self.vertices[(i + n - 1) % n];
        let b = self.vertices[i];
        let c = self.vertices[(i + 1) % n];
        (b.0 - a.0) * (c.1 - b.1) > (b.1 - a.1) * (c.0 - b.0)
    }
}

fn cubic_path(cubics: Vec<Cubic>) -> ShapePath {
    let Some(first) = cubics.first() else {
        return ShapePath::new();
    };
    let mut path = ShapePath::new().move_to(Dp(first.p0.0), Dp(first.p0.1));
    for c in cubics {
        path = path.cubic_to(
            (Dp(c.c0.0), Dp(c.c0.1)),
            (Dp(c.c1.0), Dp(c.c1.1)),
            (Dp(c.p1.0), Dp(c.p1.1)),
        );
    }
    path.close()
}

#[derive(Clone, Debug)]
pub struct Morph {
    pairs: Vec<(Cubic, Cubic)>,
}

impl Morph {
    pub fn new(start: &RoundedPolygon, end: &RoundedPolygon) -> Self {
        Self {
            pairs: super::progress::match_polygons(start, end),
        }
    }

    pub fn as_cubics(&self, progress: f32) -> Vec<Cubic> {
        let mut out: Vec<_> = self
            .pairs
            .iter()
            .map(|(a, b)| Cubic {
                p0: lerp(a.p0, b.p0, progress),
                c0: lerp(a.c0, b.c0, progress),
                c1: lerp(a.c1, b.c1, progress),
                p1: lerp(a.p1, b.p1, progress),
            })
            .collect();
        if let Some((first, rest)) = out.split_first_mut() {
            let start = first.p0;
            rest.last_mut().unwrap_or(first).p1 = start;
        }
        out
    }

    pub fn to_shape_path(&self, progress: f32) -> ShapePath {
        cubic_path(self.as_cubics(progress))
    }

    pub fn to_shape(&self, progress: f32) -> Shape {
        Shape::path(self.to_shape_path(progress))
    }
}

#[derive(Clone, Copy)]
struct PointNRound {
    point: (f32, f32),
    rounding: CornerRounding,
}

const fn point(x: f32, y: f32) -> PointNRound {
    PointNRound {
        point: (x, y),
        rounding: CornerRounding::UNROUNDED,
    }
}

const fn point_r(x: f32, y: f32, radius: f32) -> PointNRound {
    PointNRound {
        point: (x, y),
        rounding: CornerRounding {
            radius,
            smoothing: 0.0,
        },
    }
}

const fn point_rs(x: f32, y: f32, radius: f32, smoothing: f32) -> PointNRound {
    PointNRound {
        point: (x, y),
        rounding: CornerRounding { radius, smoothing },
    }
}

/// Affine matrix rotating around the origin (y down).
fn matrix_rotate(degrees: f64) -> [f64; 6] {
    let a = degrees / 180.0 * std::f64::consts::PI;
    let (sin, cos) = a.sin_cos();
    [cos, -sin, sin, cos, 0.0, 0.0]
}

/// Affine matrix scaling each axis.
fn matrix_scale(sx: f64, sy: f64) -> [f64; 6] {
    [sx, 0.0, 0.0, sy, 0.0, 0.0]
}

/// `outer(inner(p))`.
fn compose_transforms(outer: [f64; 6], inner: [f64; 6]) -> [f64; 6] {
    [
        outer[0] * inner[0] + outer[1] * inner[2],
        outer[0] * inner[1] + outer[1] * inner[3],
        outer[2] * inner[0] + outer[3] * inner[2],
        outer[2] * inner[1] + outer[3] * inner[3],
        outer[0] * inner[4] + outer[1] * inner[5] + outer[4],
        outer[2] * inner[4] + outer[3] * inner[5] + outer[5],
    ]
}

fn custom_polygon(
    points: &[PointNRound],
    reps: usize,
    center: (f32, f32),
    mirroring: bool,
) -> RoundedPolygon {
    let repeated = do_repeat(points, reps, center, mirroring);
    RoundedPolygon::with_roundings(
        repeated.iter().map(|p| p.point).collect(),
        repeated.iter().map(|p| p.rounding).collect(),
    )
}

fn do_repeat(
    points: &[PointNRound],
    reps: usize,
    center: (f32, f32),
    mirroring: bool,
) -> Vec<PointNRound> {
    if mirroring {
        let mut result = Vec::new();
        let angles: Vec<f32> = points
            .iter()
            .map(|p| {
                (p.point.1 - center.1)
                    .atan2(p.point.0 - center.0)
                    .to_degrees()
            })
            .collect();
        let distances: Vec<f32> = points
            .iter()
            .map(|p| dist(p.point.0 - center.0, p.point.1 - center.1))
            .collect();
        let actual_reps = reps * 2;
        let section_angle = 360.0 / actual_reps as f32;
        for it in 0..actual_reps {
            for index in 0..points.len() {
                let i = if it % 2 == 0 {
                    index
                } else {
                    points.len() - 1 - index
                };
                if i > 0 || it % 2 == 0 {
                    let angle = section_angle * it as f32
                        + if it % 2 == 0 {
                            angles[i]
                        } else {
                            section_angle - angles[i] + 2.0 * angles[0]
                        };
                    let angle = angle.to_radians();
                    result.push(PointNRound {
                        point: (
                            angle.cos() * distances[i] + center.0,
                            angle.sin() * distances[i] + center.1,
                        ),
                        rounding: points[i].rounding,
                    });
                }
            }
        }
        result
    } else {
        let np = points.len();
        (0..np * reps)
            .map(|it| {
                let p = points[it % np];
                let angle = (it / np) as f32 * 360.0 / reps as f32;
                PointNRound {
                    point: rotate_around(p.point, angle, center),
                    rounding: p.rounding,
                }
            })
            .collect()
    }
}

fn rotate_around(p: (f32, f32), degrees: f32, center: (f32, f32)) -> (f32, f32) {
    let a = degrees.to_radians();
    let (sin, cos) = a.sin_cos();
    let off = (p.0 - center.0, p.1 - center.1);
    (
        off.0 * cos - off.1 * sin + center.0,
        off.0 * sin + off.1 * cos + center.1,
    )
}

/// The M3 Expressive shape set (Compose `MaterialShapes`), each normalized
/// into the unit square.
pub struct MaterialShapes;

impl MaterialShapes {
    const C15: CornerRounding = CornerRounding::new(0.15);
    const C20: CornerRounding = CornerRounding::new(0.2);
    const C30: CornerRounding = CornerRounding::new(0.3);
    const C50: CornerRounding = CornerRounding::new(0.5);
    const C100: CornerRounding = CornerRounding::new(1.0);

    pub fn Circle() -> RoundedPolygon {
        RoundedPolygon::circle(10).normalized()
    }

    pub fn Square() -> RoundedPolygon {
        RoundedPolygon::rectangle(1.0, 1.0, Self::C30).normalized()
    }

    pub fn Slanted() -> RoundedPolygon {
        custom_polygon(
            &[
                point_rs(0.926, 0.970, 0.189, 0.811),
                point_rs(-0.021, 0.967, 0.187, 0.057),
            ],
            2,
            (0.5, 0.5),
            false,
        )
        .normalized()
    }

    pub fn Arch() -> RoundedPolygon {
        RoundedPolygon::with_roundings(
            (0..4)
                .map(|i| {
                    let a = 2.0 * PI * i as f32 / 4.0;
                    (a.cos(), a.sin())
                })
                .collect(),
            vec![Self::C100, Self::C100, Self::C20, Self::C20],
        )
        .transformed(matrix_rotate(-135.0))
        .normalized()
    }

    pub fn Fan() -> RoundedPolygon {
        custom_polygon(
            &[
                point_rs(1.004, 1.000, 0.148, 0.417),
                point_r(0.000, 1.000, 0.151),
                point_r(0.000, -0.003, 0.148),
                point_r(0.978, 0.020, 0.803),
            ],
            1,
            (0.5, 0.5),
            false,
        )
        .normalized()
    }

    pub fn Arrow() -> RoundedPolygon {
        custom_polygon(
            &[
                point_r(0.500, 0.892, 0.313),
                point_r(-0.216, 1.050, 0.207),
                point_rs(0.499, -0.160, 0.215, 1.000),
                point_r(1.225, 1.060, 0.211),
            ],
            1,
            (0.5, 0.5),
            false,
        )
        .normalized()
    }

    pub fn SemiCircle() -> RoundedPolygon {
        RoundedPolygon::with_roundings(
            vec![(0.8, 0.5), (-0.8, 0.5), (-0.8, -0.5), (0.8, -0.5)],
            vec![Self::C20, Self::C20, Self::C100, Self::C100],
        )
        .normalized()
    }

    pub fn Oval() -> RoundedPolygon {
        RoundedPolygon::circle(8)
            .transformed(matrix_scale(1.0, 0.64))
            .transformed(matrix_rotate(-45.0))
            .normalized()
    }

    pub fn Pill() -> RoundedPolygon {
        custom_polygon(
            &[
                point_r(0.961, 0.039, 0.426),
                point(1.001, 0.428),
                point_r(1.000, 0.609, 1.000),
            ],
            2,
            (0.5, 0.5),
            true,
        )
        .normalized()
    }

    pub fn Triangle() -> RoundedPolygon {
        RoundedPolygon::polygon(3, Self::C20)
            .transformed(matrix_rotate(-90.0))
            .normalized()
    }

    pub fn Diamond() -> RoundedPolygon {
        custom_polygon(
            &[
                point_rs(0.500, 1.096, 0.151, 0.524),
                point_r(0.040, 0.500, 0.159),
            ],
            2,
            (0.5, 0.5),
            false,
        )
        .normalized()
    }

    pub fn ClamShell() -> RoundedPolygon {
        custom_polygon(
            &[
                point_r(0.171, 0.841, 0.159),
                point_r(-0.020, 0.500, 0.140),
                point_r(0.170, 0.159, 0.159),
            ],
            2,
            (0.5, 0.5),
            false,
        )
        .normalized()
    }

    pub fn Pentagon() -> RoundedPolygon {
        custom_polygon(
            &[
                point_r(0.500, -0.009, 0.172),
                point_r(1.030, 0.365, 0.164),
                point_r(0.828, 0.970, 0.169),
            ],
            1,
            (0.5, 0.5),
            true,
        )
        .normalized()
    }

    pub fn Gem() -> RoundedPolygon {
        custom_polygon(
            &[
                point_rs(0.499, 1.023, 0.241, 0.778),
                point_r(-0.005, 0.792, 0.208),
                point_r(0.073, 0.258, 0.228),
                point_r(0.433, -0.000, 0.491),
            ],
            1,
            (0.5, 0.5),
            true,
        )
        .normalized()
    }

    pub fn Sunny() -> RoundedPolygon {
        RoundedPolygon::star(8, 1.0, 0.8, Self::C15, None).normalized()
    }

    pub fn VerySunny() -> RoundedPolygon {
        custom_polygon(
            &[point_r(0.500, 1.080, 0.085), point_r(0.358, 0.843, 0.085)],
            8,
            (0.5, 0.5),
            false,
        )
        .normalized()
    }

    pub fn Cookie4Sided() -> RoundedPolygon {
        custom_polygon(
            &[point_r(1.237, 1.236, 0.258), point_r(0.500, 0.918, 0.233)],
            4,
            (0.5, 0.5),
            false,
        )
        .normalized()
    }

    pub fn Cookie6Sided() -> RoundedPolygon {
        custom_polygon(
            &[point_r(0.723, 0.884, 0.394), point_r(0.500, 1.099, 0.398)],
            6,
            (0.5, 0.5),
            false,
        )
        .normalized()
    }

    pub fn Cookie7Sided() -> RoundedPolygon {
        RoundedPolygon::star(7, 1.0, 0.75, Self::C50, None)
            .transformed(matrix_rotate(-90.0))
            .normalized()
    }

    pub fn Cookie9Sided() -> RoundedPolygon {
        RoundedPolygon::star(9, 1.0, 0.8, Self::C50, None)
            .transformed(matrix_rotate(-90.0))
            .normalized()
    }

    pub fn Cookie12Sided() -> RoundedPolygon {
        RoundedPolygon::star(12, 1.0, 0.8, Self::C50, None)
            .transformed(matrix_rotate(-90.0))
            .normalized()
    }

    pub fn Ghostish() -> RoundedPolygon {
        custom_polygon(
            &[
                point_r(0.500, 0.0, 1.000),
                point_r(1.0, 0.0, 1.000),
                point_rs(1.0, 1.140, 0.254, 0.106),
                point_r(0.575, 0.906, 0.253),
            ],
            1,
            (0.5, 0.5),
            true,
        )
        .normalized()
    }

    pub fn Clover4Leaf() -> RoundedPolygon {
        custom_polygon(
            &[point(0.500, 0.074), point_r(0.725, -0.099, 0.476)],
            4,
            (0.5, 0.5),
            true,
        )
        .normalized()
    }

    pub fn Clover8Leaf() -> RoundedPolygon {
        custom_polygon(
            &[point(0.500, 0.036), point_r(0.758, -0.101, 0.209)],
            8,
            (0.5, 0.5),
            false,
        )
        .normalized()
    }

    pub fn Burst() -> RoundedPolygon {
        custom_polygon(
            &[point_r(0.500, -0.006, 0.006), point_r(0.592, 0.158, 0.006)],
            12,
            (0.5, 0.5),
            false,
        )
        .normalized()
    }

    pub fn SoftBurst() -> RoundedPolygon {
        custom_polygon(
            &[point_r(0.193, 0.277, 0.053), point_r(0.176, 0.055, 0.053)],
            10,
            (0.5, 0.5),
            false,
        )
        .normalized()
    }

    pub fn Boom() -> RoundedPolygon {
        custom_polygon(
            &[point_r(0.457, 0.296, 0.007), point_r(0.500, -0.051, 0.007)],
            15,
            (0.5, 0.5),
            false,
        )
        .normalized()
    }

    pub fn SoftBoom() -> RoundedPolygon {
        custom_polygon(
            &[
                point(0.733, 0.454),
                point_r(0.839, 0.437, 0.532),
                point_rs(0.949, 0.449, 0.439, 1.000),
                point_r(0.998, 0.478, 0.174),
            ],
            16,
            (0.5, 0.5),
            true,
        )
        .normalized()
    }

    pub fn Flower() -> RoundedPolygon {
        custom_polygon(
            &[
                point(0.370, 0.187),
                point_r(0.416, 0.049, 0.381),
                point_r(0.479, 0.001, 0.095),
            ],
            8,
            (0.5, 0.5),
            true,
        )
        .normalized()
    }

    pub fn Puffy() -> RoundedPolygon {
        custom_polygon(
            &[
                point(0.500, 0.053),
                point_r(0.545, -0.040, 0.405),
                point_r(0.670, -0.035, 0.426),
                point_r(0.717, 0.066, 0.574),
                point(0.722, 0.128),
                point_r(0.777, 0.002, 0.360),
                point_r(0.914, 0.149, 0.660),
                point_r(0.926, 0.289, 0.660),
                point(0.881, 0.346),
                point_r(0.940, 0.344, 0.126),
                point_r(1.003, 0.437, 0.255),
            ],
            2,
            (0.5, 0.5),
            true,
        )
        .transformed(matrix_scale(1.0, 0.742))
        .normalized()
    }

    pub fn PuffyDiamond() -> RoundedPolygon {
        custom_polygon(
            &[
                point_r(0.870, 0.130, 0.146),
                point(0.818, 0.357),
                point_r(1.000, 0.332, 0.853),
            ],
            4,
            (0.5, 0.5),
            true,
        )
        .normalized()
    }

    pub fn PixelCircle() -> RoundedPolygon {
        custom_polygon(
            &[
                point(0.500, 0.000),
                point(0.704, 0.000),
                point(0.704, 0.065),
                point(0.843, 0.065),
                point(0.843, 0.148),
                point(0.926, 0.148),
                point(0.926, 0.296),
                point(1.000, 0.296),
            ],
            2,
            (0.5, 0.5),
            true,
        )
        .normalized()
    }

    pub fn PixelTriangle() -> RoundedPolygon {
        custom_polygon(
            &[
                point(0.110, 0.500),
                point(0.113, 0.000),
                point(0.287, 0.000),
                point(0.287, 0.087),
                point(0.421, 0.087),
                point(0.421, 0.170),
                point(0.560, 0.170),
                point(0.560, 0.265),
                point(0.674, 0.265),
                point(0.675, 0.344),
                point(0.789, 0.344),
                point(0.789, 0.439),
                point(0.888, 0.439),
            ],
            1,
            (0.5, 0.5),
            true,
        )
        .normalized()
    }

    pub fn Bun() -> RoundedPolygon {
        custom_polygon(
            &[
                point(0.796, 0.500),
                point_r(0.853, 0.518, 1.0),
                point_r(0.992, 0.631, 1.0),
                point_r(0.968, 1.000, 1.0),
            ],
            2,
            (0.5, 0.5),
            true,
        )
        .normalized()
    }

    pub fn Heart() -> RoundedPolygon {
        custom_polygon(
            &[
                point_r(0.500, 0.268, 0.016),
                point_r(0.792, -0.066, 0.958),
                point_r(1.064, 0.276, 1.000),
                point_r(0.501, 0.946, 0.129),
            ],
            1,
            (0.5, 0.5),
            true,
        )
        .normalized()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_shapes() -> Vec<(&'static str, RoundedPolygon)> {
        vec![
            ("Circle", MaterialShapes::Circle()),
            ("Square", MaterialShapes::Square()),
            ("Triangle", MaterialShapes::Triangle()),
            ("Diamond", MaterialShapes::Diamond()),
            ("Heart", MaterialShapes::Heart()),
            ("Clover4Leaf", MaterialShapes::Clover4Leaf()),
            ("Cookie7Sided", MaterialShapes::Cookie7Sided()),
            ("Puffy", MaterialShapes::Puffy()),
        ]
    }

    #[test]
    fn morph_matches_unequal_outlines_and_keeps_the_seam_closed() {
        let start = MaterialShapes::Circle();
        for (name, end) in all_shapes() {
            let morph = Morph::new(&start, &end);
            let a = morph.as_cubics(0.0);
            let b = morph.as_cubics(1.0);
            let mid = morph.as_cubics(0.5);
            assert!(!mid.is_empty(), "{name}");
            assert_eq!(mid[0].p0, mid.last().unwrap().p1);
            for (i, c) in mid.iter().enumerate() {
                assert_eq!(c.c1, lerp(a[i].c1, b[i].c1, 0.5));
                let next = mid[(i + 1) % mid.len()].p0;
                assert!(dist(c.p1.0 - next.0, c.p1.1 - next.1) < 0.001, "{name}");
            }
        }
    }

    #[test]
    fn normalized_shapes_fit_the_unit_square() {
        for (name, shape) in all_shapes() {
            let (min_x, min_y, max_x, max_y) = shape.bounds();
            assert!(
                min_x >= -1e-3 && min_y >= -1e-3 && max_x <= 1.001 && max_y <= 1.001,
                "{name} escapes the unit square: {min_x} {min_y} {max_x} {max_y}"
            );
            let w = max_x - min_x;
            let h = max_y - min_y;
            assert!(
                (w - 1.0).abs() < 1e-2 || (h - 1.0).abs() < 1e-2,
                "{name} is not scaled to touch the unit box: {w}x{h}"
            );
        }
    }

    #[test]
    fn circle_outline_stays_near_the_radius() {
        let shape = MaterialShapes::Circle();
        let (min_x, min_y, max_x, max_y) = shape.bounds();
        let cx = (min_x + max_x) * 0.5;
        let cy = (min_y + max_y) * 0.5;
        let r = (max_x - min_x) * 0.5;
        for c in shape.cubics() {
            for p in [c.p0, c.c0, c.c1, c.p1] {
                let d = dist(p.0 - cx, p.1 - cy);
                assert!(
                    (d - r).abs() < r * 0.08,
                    "point {p:?} is {d} from center, radius is {r}"
                );
            }
        }
    }

    #[test]
    fn shape_path_is_closed_and_non_empty() {
        let path = MaterialShapes::Heart().to_shape_path();
        assert!(path.commands.len() > 8);
        assert!(matches!(path.commands.last(), Some(PathCommand::Close)));
    }
}
