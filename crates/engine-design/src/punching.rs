//! Punching shear of a slab or footing around a column or pile: the control perimeter, what
//! free edges and openings take from it, its properties, and the shear stress on it.
//!
//! Axes x and y lie in the slab plane and z is normal to it. The shear `V` is positive when
//! the column pushes the slab toward +z, and the moments are vectors by the right-hand rule,
//! about the column center. The stress is positive in the sense of `V`. With `V > 0`, a
//! positive `Mx` raises the stress on the +y side and a positive `My` on the −x side. The
//! stress times the depth, integrated along the perimeter, gives back `V` and the share of
//! each moment about the centroid. Lengths in m, forces in N, stresses in Pa.
//!
//! Everything a code decides comes from the caller: the distance of the perimeter from the
//! faces, its corners, which openings are near enough, the depth, the share of each moment
//! that eccentric shear carries, and the strength that `stress / strength` compares with.
//!
//! - The perimeter lies at the given distance from the faces. With rounded corners it is the
//!   true offset: arcs about the corners of a rectangle. With square corners it is the
//!   rectangle grown by that distance. A circle has no corners, so both give a circle.
//! - Only the part strictly inside the slab outline counts. A part lying on the outline is
//!   the free edge itself and does not count.
//! - Near a free edge the failure surface can surround the column or run out to the edge. To
//!   the edge, the shortest way leaves the perimeter where it is parallel to the edge's normal
//!   and runs straight along it: [`Control::to_edges`] builds that shape, with the far side of
//!   the perimeter and those legs. Where an edge cuts the closed perimeter, a straight leg is
//!   shorter than the curved or bent part it replaces, so it governs. Where the edge lies
//!   beyond, the closed one may still be shorter. The surface takes the weaker way, which for
//!   the same stress is the shorter one, so [`Control::shortest`] keeps the shortest of the
//!   closed perimeter and the ones to the edges that the caller names.
//! - An opening hides, seen from the column center, all the perimeter between the two lines
//!   that touch it. Parts hidden by several openings are taken once.
//! - The stress varies linearly over the perimeter, the elastic distribution. The plastic one,
//!   with a uniform magnitude on each side of a dividing line, needs a search for that line
//!   under shear and two moments, so it is left out.
//!
//! ```
//! use engine_design::punching::*;
//! // Illustrative values: they are not those of any code.
//! let column = Column::Rectangle { center: [0.0, 0.0], size: [0.4, 0.4], angle: 0.0 };
//! let control = Control { column, distance: 0.2, corners: Corners::Rounded };
//! let perimeter = control.closed(&Slab::default())?;
//! let u = 4.0 * 0.4 + 2.0 * std::f64::consts::PI * 0.2;
//! assert!((perimeter.length() - u).abs() < 1e-12);
//! let loads = Loads { shear: 500e3, moment_x: 0.0, moment_y: 0.0 };
//! let stresses = perimeter.stresses(loads, 0.25, [0.4, 0.4])?;
//! assert!((stresses.largest.stress - 500e3 / (u * 0.25)).abs() < 1e-6);
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, Real};
use piece::{cross, dot, sub, Cut};

mod piece;
mod stress;

pub use piece::Piece;
pub use stress::{Loads, Properties, Reinforcement, Spot, Stresses};

const PI: Real = std::f64::consts::PI;
const TAU: Real = std::f64::consts::TAU;

/// Point or vector in the slab plane, m.
pub type Point = [Real; 2];

/// Cross section of the column or pile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Column {
    /// Rectangle.
    Rectangle {
        /// Center, m.
        center: Point,
        /// Sides along its own axes, m.
        size: [Real; 2],
        /// Angle of its first side from x toward y, rad.
        angle: Real,
    },
    /// Circle.
    Circle {
        /// Center, m.
        center: Point,
        /// Diameter, m.
        diameter: Real,
    },
}

/// Corners of the perimeter around a rectangle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corners {
    /// Arcs about the corners of the column.
    Rounded,
    /// Straight sides that meet at right angles.
    Square,
}

/// Slab around the column. The default is an interior column without openings.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Slab {
    /// Simple polygon, possibly concave, that contains the column center; `None` for a slab
    /// that reaches far beyond the perimeter.
    pub outline: Option<Vec<Point>>,
    /// Openings near enough to count, as simple polygons that leave out the column center.
    pub openings: Vec<Vec<Point>>,
}

/// How the control perimeter lies around the column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Control {
    /// Column or pile.
    pub column: Column,
    /// Distance from its faces, m; zero is the column's own perimeter.
    pub distance: Real,
    /// Corners around a rectangle.
    pub corners: Corners,
}

/// Pieces of the perimeter that count.
#[derive(Clone, Debug, PartialEq)]
pub struct Perimeter {
    /// Column center, about which the moments are given, m.
    pub center: Point,
    /// Pieces, in no particular order.
    pub pieces: Vec<Piece>,
}

impl Column {
    fn center(&self) -> Point {
        match *self {
            Self::Rectangle { center, .. } | Self::Circle { center, .. } => center,
        }
    }
}

impl Control {
    /// The closed perimeter, without what lies outside the slab or behind its openings.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for sizes that are not
    /// positive, polygons that are not simple, a column center outside the slab or inside an
    /// opening, or nothing left of the perimeter.
    pub fn closed(&self, slab: &Slab) -> EResult<Perimeter> {
        self.check()?;
        self.trim(slab, self.around())
    }

    /// The perimeter that runs straight to one free edge, or to two that meet at a corner:
    /// the side of the closed perimeter that faces away from them, and legs along the normal
    /// of each edge, from where the perimeter is parallel to it up to the edge. Edge `i` goes
    /// from vertex `i` to the next one of the outline. Then the same trimming as
    /// [`Control::closed`].
    ///
    /// # Errors
    /// As [`Control::closed`], and `ENG-E-0010` without an outline, for no edge or more than
    /// two, an edge that does not exist, or two parallel edges.
    pub fn to_edges(&self, slab: &Slab, edges: &[usize]) -> EResult<Perimeter> {
        self.check()?;
        let outline = slab
            .outline
            .as_deref()
            .ok_or_else(|| invalid("A perimeter to free edges needs the slab outline."))?;
        let area = polygon(outline, "slab outline")?;
        if edges.is_empty() || edges.len() > 2 {
            return Err(invalid("Give one free edge, or two that meet at a corner."));
        }
        let mut normals = Vec::new();
        for &i in edges {
            let start = *outline
                .get(i)
                .ok_or_else(|| invalid(format!("The slab outline has no edge {i}.")))?;
            let e = sub(outline[(i + 1) % outline.len()], start);
            let length = math::hypot(e[0], e[1]) * area.signum();
            normals.push((start, [e[1] / length, -e[0] / length]));
        }
        if let [(_, a), (_, b)] = normals[..] {
            if cross(a, b).abs() < 1e-9 {
                return Err(invalid("Two free edges must not be parallel."));
            }
        }
        let tolerance = 1e-9 * self.reach();
        let mut pieces = Vec::new();
        for piece in self.around() {
            let at = normals.iter().flat_map(|(_, n)| piece.turns(*n)).collect();
            let away = |part: &Piece| {
                let normal = part.normal(0.5);
                normals.iter().all(|(_, n)| dot(normal, *n) <= 1e-9)
            };
            split(&piece, at, away, tolerance, &mut pieces);
        }
        for (i, &(start, n)) in normals.iter().enumerate() {
            let other = normals.get(1 - i).map(|(_, o)| *o);
            for side in [[-n[1], n[0]], [n[1], -n[0]]] {
                if other.is_some_and(|o| dot(side, o) >= 0.0) {
                    continue;
                }
                let from = self.tangent(side, n, tolerance);
                let reach = dot(sub(start, from), n);
                if reach > tolerance {
                    let end = [from[0] + reach * n[0], from[1] + reach * n[1]];
                    pieces.push(Piece::Line { start: from, end });
                }
            }
        }
        self.trim(slab, pieces)
    }

    /// The shortest of the closed perimeter and those to each set of free edges.
    ///
    /// # Errors
    /// As [`Control::closed`] and [`Control::to_edges`].
    pub fn shortest(&self, slab: &Slab, edge_sets: &[&[usize]]) -> EResult<Perimeter> {
        let mut best = self.closed(slab)?;
        for edges in edge_sets {
            let candidate = self.to_edges(slab, edges)?;
            if candidate.length() < best.length() {
                best = candidate;
            }
        }
        Ok(best)
    }

    fn check(&self) -> EResult<()> {
        if finite(self.distance, "control distance (m)")? < 0.0 {
            return Err(invalid("The control distance must not be negative."));
        }
        match self.column {
            Column::Rectangle {
                center,
                size,
                angle,
            } => {
                point(center, "column center (m)")?;
                positive(size[0], "column side (m)")?;
                positive(size[1], "column side (m)")?;
                finite(angle, "column angle (rad)").map(|_| ())
            }
            Column::Circle { center, diameter } => {
                point(center, "column center (m)")?;
                positive(diameter, "column diameter (m)").map(|_| ())
            }
        }
    }

    /// Largest distance of the perimeter from the column center, m.
    fn reach(&self) -> Real {
        match self.column {
            Column::Rectangle { size, .. } => math::hypot(size[0], size[1]) / 2.0 + self.distance,
            Column::Circle { diameter, .. } => diameter / 2.0 + self.distance,
        }
    }

    /// Size by which the rectangle grows before the arcs, if any.
    fn grow(&self) -> Real {
        match self.corners {
            Corners::Rounded => 0.0,
            Corners::Square => self.distance,
        }
    }

    /// The closed perimeter, counterclockwise.
    fn around(&self) -> Vec<Piece> {
        let d = self.distance;
        match self.column {
            Column::Circle { center, diameter } => vec![Piece::Arc {
                center,
                radius: diameter / 2.0 + d,
                start: 0.0,
                sweep: TAU,
            }],
            Column::Rectangle {
                center,
                size,
                angle,
            } => {
                let (s, c) = math::sin_cos(angle);
                let place = |[x, y]: Point| [center[0] + c * x - s * y, center[1] + s * x + c * y];
                let [a, b] = [size[0] / 2.0 + self.grow(), size[1] / 2.0 + self.grow()];
                let corners = [[a, -b], [a, b], [-a, b], [-a, -b]];
                let normals = [[1.0, 0.0], [0.0, 1.0], [-1.0, 0.0], [0.0, -1.0]];
                let shift = d - self.grow();
                let mut pieces = Vec::new();
                for k in 0..4 {
                    let [p, q] = [corners[k], corners[(k + 1) % 4]];
                    let [nx, ny] = normals[k];
                    pieces.push(Piece::Line {
                        start: place([p[0] + shift * nx, p[1] + shift * ny]),
                        end: place([q[0] + shift * nx, q[1] + shift * ny]),
                    });
                    if shift > 0.0 {
                        pieces.push(Piece::Arc {
                            center: place(q),
                            radius: shift,
                            start: angle + k as Real * PI / 2.0,
                            sweep: PI / 2.0,
                        });
                    }
                }
                pieces
            }
        }
    }

    /// Point of the closed perimeter farthest along `side`; on a straight part, its end
    /// farthest along `n`.
    fn tangent(&self, side: Point, n: Point, tolerance: Real) -> Point {
        let (radius, corners) = match self.column {
            Column::Circle { center, diameter } => (diameter / 2.0 + self.distance, vec![center]),
            Column::Rectangle {
                center,
                size,
                angle,
            } => {
                let (s, c) = math::sin_cos(angle);
                let [a, b] = [size[0] / 2.0 + self.grow(), size[1] / 2.0 + self.grow()];
                let corners = [[a, -b], [a, b], [-a, b], [-a, -b]]
                    .map(|[x, y]| [center[0] + c * x - s * y, center[1] + s * x + c * y]);
                (self.distance - self.grow(), corners.to_vec())
            }
        };
        let mut best = corners[0];
        for &p in &corners[1..] {
            let ahead = dot(sub(p, best), side);
            if ahead > tolerance || (ahead >= -tolerance && dot(sub(p, best), n) > 0.0) {
                best = p;
            }
        }
        [best[0] + radius * side[0], best[1] + radius * side[1]]
    }

    /// Keeps what lies strictly inside the outline and outside the shadows of the openings.
    fn trim(&self, slab: &Slab, pieces: Vec<Piece>) -> EResult<Perimeter> {
        let center = self.column.center();
        let tolerance = 1e-9 * self.reach();
        let mut cuts = Vec::new();
        if let Some(outline) = &slab.outline {
            polygon(outline, "slab outline")?;
            if !inside(outline, center, tolerance) {
                return Err(invalid(
                    "The column center must be inside the slab outline.",
                ));
            }
            for (i, &from) in outline.iter().enumerate() {
                let direction = sub(outline[(i + 1) % outline.len()], from);
                cuts.push(Cut {
                    from,
                    direction,
                    reach: 1.0,
                });
            }
        }
        let mut shadows = Vec::new();
        for opening in &slab.openings {
            polygon(opening, "opening")?;
            let shadow = Shadow::of(opening, center, tolerance)?;
            for angle in [shadow.from, shadow.from + shadow.width] {
                let (s, c) = math::sin_cos(angle);
                cuts.push(Cut {
                    from: center,
                    direction: [c, s],
                    reach: Real::INFINITY,
                });
            }
            shadows.push(shadow);
        }
        let keep = |part: &Piece| {
            let p = part.point(0.5);
            let within = slab
                .outline
                .as_ref()
                .is_none_or(|outline| inside(outline, p, tolerance));
            within && !shadows.iter().any(|s| s.hides(sub(p, center)))
        };
        let mut kept = Vec::new();
        for piece in &pieces {
            let at = cuts.iter().flat_map(|cut| piece.crossings(cut)).collect();
            split(piece, at, keep, tolerance, &mut kept);
        }
        if kept.is_empty() {
            return Err(invalid(
                "Slab edges and openings leave nothing of the control perimeter; check them.",
            ));
        }
        Ok(Perimeter {
            center,
            pieces: kept,
        })
    }
}

/// Directions, seen from the column center, that an opening hides.
struct Shadow {
    /// First direction, rad.
    from: Real,
    /// Angle it spans counterclockwise, rad.
    width: Real,
}

impl Shadow {
    fn of(opening: &[Point], center: Point, tolerance: Real) -> EResult<Self> {
        let touches = || invalid("An opening must leave out the column center.");
        let rays: Vec<Point> = opening.iter().map(|&p| sub(p, center)).collect();
        if rays.iter().any(|r| math::hypot(r[0], r[1]) <= tolerance) {
            return Err(touches());
        }
        // Angles of the vertices, followed continuously along the edges.
        let (mut turned, mut least, mut most) = (0.0, 0.0, 0.0);
        for (i, &r) in rays.iter().enumerate() {
            let next = rays[(i + 1) % rays.len()];
            let (across, along) = (cross(r, next), dot(r, next));
            if across.abs() <= tolerance * math::hypot(r[0], r[1]) && along < 0.0 {
                return Err(touches());
            }
            turned += math::atan2(across, along);
            least = Real::min(least, turned);
            most = Real::max(most, turned);
        }
        if turned.abs() > PI {
            return Err(touches());
        }
        Ok(Self {
            from: math::atan2(rays[0][1], rays[0][0]) + least,
            width: most - least,
        })
    }

    fn hides(&self, ray: Point) -> bool {
        self.width >= TAU || (math::atan2(ray[1], ray[0]) - self.from).rem_euclid(TAU) <= self.width
    }
}

/// Splits a piece at some fractions and keeps the parts longer than `shortest` that pass.
fn split(
    piece: &Piece,
    mut at: Vec<Real>,
    keep: impl Fn(&Piece) -> bool,
    shortest: Real,
    out: &mut Vec<Piece>,
) {
    at.retain(|&t| t > 0.0 && t < 1.0);
    at.extend([0.0, 1.0]);
    at.sort_by(Real::total_cmp);
    for pair in at.windows(2) {
        let part = piece.part(pair[0], pair[1]);
        if part.length() > shortest && keep(&part) {
            out.push(part);
        }
    }
}

fn point(p: Point, name: &str) -> EResult<()> {
    finite(p[0], name)?;
    finite(p[1], name).map(|_| ())
}

/// Checks that a polygon is simple and returns its signed area, positive counterclockwise.
fn polygon(points: &[Point], name: &str) -> EResult<Real> {
    if points.len() < 3 {
        return Err(invalid(format!(
            "The {name} needs at least three vertices."
        )));
    }
    for &p in points {
        point(p, name)?;
    }
    let n = points.len();
    let edge = |i: usize| (points[i], points[(i + 1) % n]);
    for i in 0..n {
        let (a, b) = edge(i);
        if a == b {
            return Err(invalid(format!("The {name} repeats a vertex.")));
        }
        for j in i + 2..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            let (c, d) = edge(j);
            if touch(a, b, c, d) {
                return Err(invalid(format!("The {name} must not cross itself.")));
            }
        }
    }
    let area = (0..n).map(|i| cross(edge(i).0, edge(i).1)).sum::<Real>() / 2.0;
    if area == 0.0 {
        return Err(invalid(format!("The {name} encloses no area.")));
    }
    Ok(area)
}

/// Whether two segments share a point.
fn touch(a: Point, b: Point, c: Point, d: Point) -> bool {
    let side = |p: Point, q: Point, r: Point| cross(sub(q, p), sub(r, p));
    let on = |p: Point, q: Point, r: Point| {
        side(p, q, r) == 0.0
            && r[0] >= p[0].min(q[0])
            && r[0] <= p[0].max(q[0])
            && r[1] >= p[1].min(q[1])
            && r[1] <= p[1].max(q[1])
    };
    let [s1, s2, s3, s4] = [side(a, b, c), side(a, b, d), side(c, d, a), side(c, d, b)];
    (s1 * s2 < 0.0 && s3 * s4 < 0.0) || on(a, b, c) || on(a, b, d) || on(c, d, a) || on(c, d, b)
}

/// Whether a point lies inside a polygon, farther than `tolerance` from its edges.
fn inside(points: &[Point], p: Point, tolerance: Real) -> bool {
    let n = points.len();
    let mut crossings = 0;
    for i in 0..n {
        let (a, b) = (points[i], points[(i + 1) % n]);
        let e = sub(b, a);
        let t = (dot(sub(p, a), e) / dot(e, e)).clamp(0.0, 1.0);
        let near = sub(p, [a[0] + t * e[0], a[1] + t * e[1]]);
        if math::hypot(near[0], near[1]) <= tolerance {
            return false;
        }
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * e[0] {
            crossings += 1;
        }
    }
    crossings % 2 == 1
}
