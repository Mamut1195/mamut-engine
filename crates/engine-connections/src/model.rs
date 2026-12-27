//! Geometry and forces that every module shares.
use crate::polygon;
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, Real};

/// Point of the plane of the connection, `[x, y]` in m.
pub type Point = [Real; 2];

/// Force and moment on a connection, at a point of its plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Action {
    /// Force along x, y, and z, N. A positive z separates the parts.
    pub force: [Real; 3],
    /// Moment about axes parallel to x, y, and z through `at`, N·m.
    pub moment: [Real; 3],
    /// Point where the force acts and about which the moment is given.
    pub at: Point,
}

impl Action {
    /// Force in the plane, without moment, through a point.
    pub fn in_plane(force: Point, at: Point) -> Self {
        Self {
            force: [force[0], force[1], 0.0],
            moment: [0.0; 3],
            at,
        }
    }

    /// Force along z and the two moments that bend the plate, about a point.
    pub fn out_of_plane(force: Real, moment: Point, at: Point) -> Self {
        Self {
            force: [0.0, 0.0, force],
            moment: [moment[0], moment[1], 0.0],
            at,
        }
    }

    /// The same action, with its moment about another point.
    pub fn about(&self, point: Point) -> Self {
        let [fx, fy, fz] = self.force;
        let [x, y] = [self.at[0] - point[0], self.at[1] - point[1]];
        Self {
            force: self.force,
            moment: [
                self.moment[0] + y * fz,
                self.moment[1] - x * fz,
                self.moment[2] + x * fy - y * fx,
            ],
            at: point,
        }
    }

    /// Sum of two actions, about the point of the first one.
    pub fn plus(&self, other: &Self) -> Self {
        let other = other.about(self.at);
        Self {
            force: [0, 1, 2].map(|i| self.force[i] + other.force[i]),
            moment: [0, 1, 2].map(|i| self.moment[i] + other.moment[i]),
            at: self.at,
        }
    }

    /// Force and moment times a factor; −1 gives the reaction.
    pub fn times(&self, factor: Real) -> Self {
        Self {
            force: self.force.map(|v| v * factor),
            moment: self.moment.map(|v| v * factor),
            at: self.at,
        }
    }

    pub(crate) fn check(&self) -> EResult<()> {
        for value in self.force {
            finite(value, "force (N)")?;
        }
        for value in self.moment {
            finite(value, "moment (N·m)")?;
        }
        for value in self.at {
            finite(value, "point of the action (m)")?;
        }
        Ok(())
    }
}

/// Small rigid motion of one connected part relative to the other, at the origin.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Motion {
    /// Displacement of the origin, m.
    pub translation: [Real; 3],
    /// Rotation, rad.
    pub rotation: [Real; 3],
}

impl Motion {
    /// Displacement of a point of the plane, m.
    pub fn at(&self, [x, y]: Point) -> [Real; 3] {
        let ([ux, uy, uz], [rx, ry, rz]) = (self.translation, self.rotation);
        [ux - rz * y, uy + rz * x, uz + rx * y - ry * x]
    }
}

/// Axes of a member inside those of the connection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Axes {
    /// Their origin, in the axes of the connection, m.
    pub origin: Point,
    /// Angle from the x axis of the connection to theirs, rad.
    pub angle: Real,
}

impl Axes {
    /// A local point, in the axes of the connection.
    pub fn point(&self, local: Point) -> Point {
        let [x, y] = turn(local, self.angle);
        [x + self.origin[0], y + self.origin[1]]
    }

    /// An action in these axes, given in those of the connection.
    pub fn action(&self, local: &Action) -> Action {
        let rotate = |v: [Real; 3]| {
            let [x, y] = turn([v[0], v[1]], self.angle);
            [x, y, v[2]]
        };
        Action {
            force: rotate(local.force),
            moment: rotate(local.moment),
            at: self.point(local.at),
        }
    }
}

fn turn([x, y]: Point, angle: Real) -> Point {
    let (s, c) = math::sin_cos(angle);
    [x * c - y * s, x * s + y * c]
}

/// Flat plate of constant thickness.
#[derive(Clone, Debug, PartialEq)]
pub struct Plate {
    outline: Vec<Point>,
    thickness: Real,
}

impl Plate {
    /// Plate from its corners, in either direction and without repeating the first one.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for fewer than three
    /// corners, no area, sides that cross, or a thickness that is not positive.
    pub fn new(mut outline: Vec<Point>, thickness: Real) -> EResult<Self> {
        positive(thickness, "plate thickness (m)")?;
        for value in outline.iter().flatten() {
            finite(*value, "plate corner (m)")?;
        }
        if outline.len() < 3 {
            return Err(invalid("A plate needs at least three corners."));
        }
        if polygon::sides_cross(&outline) {
            return Err(invalid(
                "The sides of the plate cross or fold back; give its corners in order.",
            ));
        }
        let area = polygon::area(&outline);
        if area < 0.0 {
            outline.reverse();
        }
        Ok(Self { outline, thickness })
    }

    /// Rectangle centered at the origin, with its `[x, y]` size in m.
    ///
    /// # Errors
    /// As [`Self::new`].
    pub fn rectangle(size: Point, thickness: Real) -> EResult<Self> {
        let x = positive(size[0], "plate size along x (m)")? / 2.0;
        let y = positive(size[1], "plate size along y (m)")? / 2.0;
        Self::new(vec![[-x, -y], [x, -y], [x, y], [-x, y]], thickness)
    }

    /// Corners, counterclockwise, m.
    pub fn outline(&self) -> &[Point] {
        &self.outline
    }

    /// Thickness, m.
    pub fn thickness(&self) -> Real {
        self.thickness
    }

    /// Area without holes, m².
    pub fn area(&self) -> Real {
        polygon::area(&self.outline)
    }

    /// Whether a point is inside the outline.
    pub fn contains(&self, point: Point) -> bool {
        polygon::contains(&self.outline, point)
    }

    /// Distance from an inner point to the outline along a unit direction, m.
    pub(crate) fn edge_distance(&self, from: Point, direction: Point) -> Real {
        polygon::exit(&self.outline, from, direction)
    }

    pub(crate) fn check_holes(&self, bolts: &[Bolt]) -> EResult<()> {
        if bolts.is_empty() {
            return Err(invalid("Give at least one bolt."));
        }
        for (i, bolt) in bolts.iter().enumerate() {
            bolt.check()?;
            if !self.contains(bolt.at) {
                return Err(invalid(format!("Bolt {i} is outside the plate; move it.")));
            }
        }
        Ok(())
    }
}

/// Bolt or anchor, and its round hole.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bolt {
    /// Center, m.
    pub at: Point,
    /// Diameter of the shank, m.
    pub diameter: Real,
    /// Diameter of the hole, m, with any allowance the code asks for.
    pub hole: Real,
}

impl Bolt {
    /// Equal bolts in `[columns, rows]`, `[x, y]` apart, centered at the origin. They go
    /// along x first, from the lowest row.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for no bolts or sizes that are not positive.
    pub fn grid(
        [columns, rows]: [usize; 2],
        spacing: Point,
        diameter: Real,
        hole: Real,
    ) -> EResult<Vec<Self>> {
        if columns == 0 || rows == 0 {
            return Err(invalid("A grid needs at least one row and one column."));
        }
        for value in spacing {
            positive(value, "bolt spacing (m)")?;
        }
        let place =
            |i: usize, count: usize, gap: Real| (i as Real - (count - 1) as Real / 2.0) * gap;
        let mut bolts = Vec::with_capacity(columns * rows);
        for row in 0..rows {
            for column in 0..columns {
                let bolt = Self {
                    at: [
                        place(column, columns, spacing[0]),
                        place(row, rows, spacing[1]),
                    ],
                    diameter,
                    hole,
                };
                bolt.check()?;
                bolts.push(bolt);
            }
        }
        Ok(bolts)
    }

    pub(crate) fn check(&self) -> EResult<()> {
        finite(self.at[0], "bolt x (m)")?;
        finite(self.at[1], "bolt y (m)")?;
        positive(self.diameter, "bolt diameter (m)")?;
        if finite(self.hole, "bolt hole (m)")? < self.diameter {
            return Err(invalid("A hole cannot be smaller than its bolt."));
        }
        Ok(())
    }
}

/// Slotted hole: as wide as the round one, with round ends, and its bolt in the middle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    /// Whole length, with its ends, m.
    pub length: Real,
    /// From x to its length, rad.
    pub angle: Real,
}

impl Slot {
    /// Size of the slot along a unit direction, m, for its width.
    pub fn size(&self, width: Real, [dx, dy]: Point) -> Real {
        let (s, c) = math::sin_cos(self.angle);
        width + (self.length - width) * (c * dx + s * dy).abs()
    }

    pub(crate) fn check(&self, width: Real) -> EResult<()> {
        finite(self.angle, "angle of a slot (rad)")?;
        if finite(self.length, "length of a slot (m)")? < width {
            return Err(invalid("A slot cannot be shorter than its width."));
        }
        Ok(())
    }

    /// How far a slot of some width reaches back from its middle, against a unit direction, on
    /// a line at a distance `off` to the left of it, m; `None` if the line misses it.
    pub(crate) fn back(&self, width: Real, [dx, dy]: Point, off: Real) -> Option<Real> {
        let (r, half) = (width / 2.0, (self.length - width) / 2.0);
        let (sin, cos) = math::sin_cos(self.angle);
        // The slot seen from the line: along it, and to its left, which is taken positive.
        let (mut c, mut s) = (cos * dx + sin * dy, sin * dx - cos * dy);
        if s < 0.0 {
            (c, s) = (-c, -s);
        }
        // Circles along the slot that the line crosses, by their distance to the middle.
        let (mut low, mut high) = (-half, half);
        if s * half > 1e-12 * width {
            low = low.max((off - r) / s);
            high = high.min((off + r) / s);
        } else if off.abs() >= r {
            return None;
        }
        if low >= high && half > 0.0 {
            return None;
        }
        let best = if s * half > 1e-12 * width {
            ((off - r * c) / s).clamp(low, high)
        } else {
            -half * c.signum()
        };
        let q = off - best * s;
        Some(-best * c + math::sqrt((r * r - q * q).max(0.0)))
    }
}

/// Straight weld.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weld {
    /// One end, m.
    pub from: Point,
    /// The other end, m.
    pub to: Point,
    /// Effective throat, m.
    pub throat: Real,
}

impl Weld {
    /// Welds of equal throat along a line of points.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for fewer than two points, a weld without length, or a
    /// throat that is not positive.
    pub fn path(points: &[Point], throat: Real) -> EResult<Vec<Self>> {
        if points.len() < 2 {
            return Err(invalid("A line of welds needs at least two points."));
        }
        let welds: Vec<_> = points
            .windows(2)
            .map(|p| Self {
                from: p[0],
                to: p[1],
                throat,
            })
            .collect();
        welds.iter().try_for_each(Self::check)?;
        Ok(welds)
    }

    /// Length, m.
    pub fn length(&self) -> Real {
        math::hypot(self.to[0] - self.from[0], self.to[1] - self.from[1])
    }

    /// Point at a share of the length, from 0 to 1.
    pub(crate) fn at(&self, share: Real) -> Point {
        [0, 1].map(|i| self.from[i] + share * (self.to[i] - self.from[i]))
    }

    pub(crate) fn check(&self) -> EResult<()> {
        for value in self.from.iter().chain(&self.to) {
            finite(*value, "weld end (m)")?;
        }
        positive(self.length(), "weld length (m)")?;
        positive(self.throat, "weld throat (m)").map(|_| ())
    }
}
