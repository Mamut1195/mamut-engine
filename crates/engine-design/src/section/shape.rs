//! Geometry: polygon with holes, bars, and gross properties.
use crate::{finite, invalid, positive};
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::PI;

/// Sides of the polygon that stands for a circle.
const CIRCLE_SIDES: usize = 64;

/// Concrete outline with holes; points are `[y, z]` in m.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    /// The outline counterclockwise first, then the holes clockwise.
    loops: Vec<Vec<[Real; 2]>>,
}

/// Properties of the gross concrete, without bars.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Properties {
    /// Area, m².
    pub area: Real,
    /// Centroid `[y, z]`, m.
    pub centroid: [Real; 2],
    /// Integral of z² about the centroid, m⁴.
    pub iy: Real,
    /// Integral of y² about the centroid, m⁴.
    pub iz: Real,
    /// Integral of y z about the centroid, m⁴.
    pub iyz: Real,
    /// Largest and smallest second moments, m⁴.
    pub principal: [Real; 2],
    /// Angle from y toward z of the axis with the smallest second moment about it, rad.
    pub angle: Real,
}

/// One reinforcing bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    /// Area, m².
    pub area: Real,
    /// Position along local y, m.
    pub y: Real,
    /// Position along local z, m.
    pub z: Real,
}

impl Bar {
    /// Bars around a rectangle centered at the origin, all with the same `area`.
    ///
    /// `cover` goes from the concrete face to the bar center. `along_width` and
    /// `along_height` count the bars of each face, corners included; both start at 2.
    ///
    /// # Errors
    /// `ENG-E-0010` for fewer than two bars per face or a cover that leaves no room.
    pub fn rectangle(
        width: Real,
        height: Real,
        cover: Real,
        along_width: usize,
        along_height: usize,
        area: Real,
    ) -> EResult<Vec<Self>> {
        positive(cover, "cover (m)")?;
        let half = [finite(height, "height")?, finite(width, "width")?].map(|v| v / 2.0 - cover);
        if half.iter().any(|v| *v <= 0.0) || along_width < 2 || along_height < 2 {
            return Err(invalid(
                "Bars of a rectangle: at least two per face, and a cover below half of each side.",
            ));
        }
        let at = |i: usize, count: usize, half: Real| {
            half * (2.0 * i as Real / (count - 1) as Real - 1.0)
        };
        let mut bars = Vec::new();
        for i in 0..along_height {
            for j in 0..along_width {
                if i == 0 || i + 1 == along_height || j == 0 || j + 1 == along_width {
                    let (y, z) = (at(i, along_height, half[0]), at(j, along_width, half[1]));
                    bars.push(Self { area, y, z });
                }
            }
        }
        Ok(bars)
    }

    /// `count` equal bars on a circle of `radius` centered at the origin, from the +y axis.
    ///
    /// # Errors
    /// `ENG-E-0010` without bars or for a radius that is not positive.
    pub fn circle(radius: Real, count: usize, area: Real) -> EResult<Vec<Self>> {
        positive(radius, "radius (m)")?;
        if count == 0 {
            return Err(invalid("Bars of a circle: at least one."));
        }
        Ok((0..count)
            .map(|i| {
                let angle = 2.0 * PI * i as Real / count as Real;
                Self {
                    area,
                    y: radius * math::cos(angle),
                    z: radius * math::sin(angle),
                }
            })
            .collect())
    }
}

/// Twice the signed area of the triangle a, b, c.
fn turn(a: [Real; 2], b: [Real; 2], c: [Real; 2]) -> Real {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn distance(a: [Real; 2], b: [Real; 2]) -> Real {
    math::hypot(b[0] - a[0], b[1] - a[1])
}

/// Whether two sides cross away from their ends. Touching within rounding does not count.
fn cross(a: [Real; 2], b: [Real; 2], c: [Real; 2], d: [Real; 2]) -> bool {
    let (long, other) = (distance(a, b), distance(c, d));
    let apart = |p: Real, q: Real, side: Real| {
        let least = 1e-12 * side * (long + other);
        (p > least && q < -least) || (p < -least && q > least)
    };
    apart(turn(a, b, c), turn(a, b, d), long) && apart(turn(c, d, a), turn(c, d, b), other)
}

fn on_side(points: &[[Real; 2]], p: [Real; 2]) -> bool {
    edges(points).any(|(a, b)| {
        let length = distance(a, b);
        let along = (p[0] - a[0]) * (b[0] - a[0]) + (p[1] - a[1]) * (b[1] - a[1]);
        turn(a, b, p).abs() <= 1e-12 * length * length
            && along >= -1e-12 * length * length
            && along <= (1.0 + 1e-12) * length * length
    })
}

fn edges(points: &[[Real; 2]]) -> impl Iterator<Item = ([Real; 2], [Real; 2])> + '_ {
    let next = points.iter().cycle().skip(1);
    points.iter().copied().zip(next.copied())
}

/// Area and first moments of one loop, about `origin`.
fn first_moments(points: &[[Real; 2]], origin: [Real; 2]) -> [Real; 3] {
    let mut sum = [0.0; 3];
    for (a, b) in edges(points) {
        let [a, b] = [a, b].map(|p| [p[0] - origin[0], p[1] - origin[1]]);
        let cross = a[0] * b[1] - b[0] * a[1];
        sum[0] += cross / 2.0;
        sum[1] += cross * (a[0] + b[0]) / 6.0;
        sum[2] += cross * (a[1] + b[1]) / 6.0;
    }
    sum
}

fn inside(points: &[[Real; 2]], p: [Real; 2]) -> bool {
    let mut odd = false;
    for (a, b) in edges(points) {
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
        {
            odd = !odd;
        }
    }
    odd
}

impl Shape {
    /// Outline from its corners, in either direction and without repeating the first one.
    ///
    /// # Errors
    /// `ENG-E-0008` for nonfinite values; `ENG-E-0010` for fewer than three points, zero area,
    /// or sides that cross.
    pub fn polygon(points: Vec<[Real; 2]>) -> EResult<Self> {
        let mut shape = Self { loops: Vec::new() };
        shape.push(points, true)?;
        Ok(shape)
    }

    /// Rectangle centered at the origin: `width` along z and `height` along y, m.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for sizes that are not finite and positive.
    pub fn rectangle(width: Real, height: Real) -> EResult<Self> {
        let z = positive(width, "width (m)")? / 2.0;
        let y = positive(height, "height (m)")? / 2.0;
        Self::polygon(vec![[-y, -z], [y, -z], [y, z], [-y, z]])
    }

    /// Circle centered at the origin, as a regular polygon of 64 sides with the same area.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for a diameter that is not finite and positive.
    pub fn circle(diameter: Real) -> EResult<Self> {
        let radius = positive(diameter, "diameter (m)")? / 2.0;
        let step = 2.0 * PI / CIRCLE_SIDES as Real;
        let equal_area = radius * math::sqrt(step / math::sin(step));
        Self::polygon(
            (0..CIRCLE_SIDES)
                .map(|i| {
                    // Half a step off, so that each axis meets a side and not a corner.
                    let angle = (i as Real + 0.5) * step;
                    [equal_area * math::cos(angle), equal_area * math::sin(angle)]
                })
                .collect(),
        )
    }

    /// Adds a hole.
    ///
    /// # Errors
    /// As [`Self::polygon`], and `ENG-E-0010` when the hole is not inside the concrete.
    pub fn with_hole(mut self, points: Vec<[Real; 2]>) -> EResult<Self> {
        if points.iter().any(|p| !self.contains(*p)) {
            return Err(invalid("A hole must be inside the concrete."));
        }
        self.push(points, false)?;
        Ok(self)
    }

    /// The same shape with the origin at its centroid, where the analysis puts the bar axis.
    pub fn centered(mut self) -> Self {
        let [y, z] = self.properties().centroid;
        self.shift([-y, -z]);
        self
    }

    pub(super) fn shift(&mut self, by: [Real; 2]) {
        for point in self.loops.iter_mut().flatten() {
            *point = [point[0] + by[0], point[1] + by[1]];
        }
    }

    /// Whether all of `other` is concrete of this shape; sides may touch.
    pub(super) fn holds(&self, other: &Self) -> bool {
        let covers_hole = self.loops[1..].iter().any(|hole| {
            let mut hole = hole.clone();
            hole.reverse();
            other.overlaps(&Self { loops: vec![hole] })
        });
        !self.crosses(other)
            && !covers_hole
            && other.samples().all(|p| {
                let out = |l: &Vec<[Real; 2]>| !on_side(l, p) && !inside(l, p);
                !out(&self.loops[0])
            })
    }

    /// Whether the two shapes share some area.
    pub(super) fn overlaps(&self, other: &Self) -> bool {
        let within = |a: &Self, b: &Self| {
            a.samples()
                .chain([a.interior()])
                .any(|p| b.contains(p) && !b.loops.iter().any(|l| on_side(l, p)))
        };
        self.crosses(other) || within(self, other) || within(other, self)
    }

    fn crosses(&self, other: &Self) -> bool {
        self.edges()
            .any(|(a, b)| other.edges().any(|(c, d)| cross(a, b, c, d)))
    }

    /// Corners and middles of the sides.
    fn samples(&self) -> impl Iterator<Item = [Real; 2]> + '_ {
        self.edges()
            .flat_map(|(a, b)| [a, [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]])
    }

    /// Some point strictly inside: the middle of the widest chord at a height without corners.
    fn interior(&self) -> [Real; 2] {
        let mut heights: Vec<_> = self.loops.iter().flatten().map(|p| p[1]).collect();
        heights.sort_by(Real::total_cmp);
        let gap = heights
            .windows(2)
            .max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0])));
        let z = gap.map_or(0.0, |g| (g[0] + g[1]) / 2.0);
        let mut chord: Vec<_> = self
            .edges()
            .filter(|(a, b)| (a[1] > z) != (b[1] > z))
            .map(|(a, b)| a[0] + (z - a[1]) / (b[1] - a[1]) * (b[0] - a[0]))
            .collect();
        chord.sort_by(Real::total_cmp);
        let widest = chord
            .chunks_exact(2)
            .max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0])));
        [widest.map_or(0.0, |c| (c[0] + c[1]) / 2.0), z]
    }

    /// Area and perimeter inside the line at `depth` from the outline, without its holes.
    ///
    /// `None` when the outline is too narrow for that line.
    pub(crate) fn inset(&self, depth: Real) -> Option<(Real, Real)> {
        let mut points = self.loops[0].clone();
        // Corners in a straight line have no meeting point.
        loop {
            let n = points.len();
            let flat = (0..n).find(|&i| {
                let (a, b, c) = (points[(i + n - 1) % n], points[i], points[(i + 1) % n]);
                let size = distance(a, b) * distance(b, c);
                turn(a, b, c).abs() <= 1e-12 * size
            });
            match flat {
                Some(i) if n > 3 => points.remove(i),
                _ => break,
            };
        }
        let n = points.len();
        let normal = |i: usize| {
            let (a, b) = (points[i % n], points[(i + 1) % n]);
            let length = distance(a, b);
            [(a[1] - b[1]) / length, (b[0] - a[0]) / length]
        };
        let line: Vec<_> = (0..n)
            .map(|i| {
                let ([a, b], [c, d]) = (normal(i + n - 1), normal(i));
                let shift = depth / (1.0 + a * c + b * d);
                [
                    points[i][0] + shift * (a + c),
                    points[i][1] + shift * (b + d),
                ]
            })
            .collect();
        // Every side keeps its direction, and the line does not cross itself or the outline.
        let kept = edges(&points).zip(edges(&line)).all(|((a, b), (c, d))| {
            (b[0] - a[0]) * (d[0] - c[0]) + (b[1] - a[1]) * (d[1] - c[1]) > 0.0
        });
        let line = Self::polygon(line).ok()?;
        if !kept || line.crosses(self) {
            return None;
        }
        let perimeter = line.edges().map(|(a, b)| distance(a, b)).sum();
        Some((line.properties().area, perimeter))
    }

    /// Distance from a point to the outline, without its holes.
    pub(super) fn depth_of(&self, p: [Real; 2]) -> Real {
        edges(&self.loops[0]).fold(Real::INFINITY, |least, (a, b)| {
            let side = [b[0] - a[0], b[1] - a[1]];
            let length = side[0] * side[0] + side[1] * side[1];
            let along = (p[0] - a[0]) * side[0] + (p[1] - a[1]) * side[1];
            let share = (along / length).clamp(0.0, 1.0);
            least.min(distance(
                p,
                [a[0] + share * side[0], a[1] + share * side[1]],
            ))
        })
    }

    /// Area of the concrete whose position along a unit `direction` passes `limit`.
    pub(super) fn area_beyond(&self, direction: [Real; 2], limit: Real) -> Real {
        let past = |p: [Real; 2]| p[0] * direction[0] + p[1] * direction[1] - limit;
        let part = |points: &Vec<[Real; 2]>| {
            let mut kept = Vec::with_capacity(points.len() + 2);
            for (a, b) in edges(points) {
                let (from, to) = (past(a), past(b));
                if from >= 0.0 {
                    kept.push(a);
                }
                if (from > 0.0 && to < 0.0) || (from < 0.0 && to > 0.0) {
                    let share = from / (from - to);
                    kept.push([a[0] + share * (b[0] - a[0]), a[1] + share * (b[1] - a[1])]);
                }
            }
            // Pieces joined along the cut add no area there, and holes subtract theirs.
            kept.first()
                .map_or(0.0, |origin| first_moments(&kept, *origin)[0])
        };
        self.loops.iter().map(part).sum()
    }

    /// Whether a point is in the concrete, outside the holes.
    pub fn contains(&self, point: [Real; 2]) -> bool {
        self.loops.iter().filter(|l| inside(l, point)).count() == 1
    }

    /// Gross area, centroid, and second moments.
    pub fn properties(&self) -> Properties {
        // Measured from a corner, so that a far origin does not lose digits.
        let origin = self.loops[0][0];
        let mut first = [0.0; 3];
        for points in &self.loops {
            for (sum, part) in first.iter_mut().zip(first_moments(points, origin)) {
                *sum += part;
            }
        }
        let area = first[0];
        let centroid = [first[1] / area + origin[0], first[2] / area + origin[1]];
        let (mut iy, mut iz, mut iyz) = (0.0, 0.0, 0.0);
        for (a, b) in self.edges() {
            let [a, b] = [a, b].map(|p| [p[0] - centroid[0], p[1] - centroid[1]]);
            let cross = a[0] * b[1] - b[0] * a[1];
            iz += cross * (a[0] * a[0] + a[0] * b[0] + b[0] * b[0]) / 12.0;
            iy += cross * (a[1] * a[1] + a[1] * b[1] + b[1] * b[1]) / 12.0;
            iyz +=
                cross * (a[0] * b[1] + 2.0 * a[0] * a[1] + 2.0 * b[0] * b[1] + b[0] * a[1]) / 24.0;
        }
        let (mean, half) = ((iy + iz) / 2.0, (iz - iy) / 2.0);
        let radius = math::sqrt(half * half + iyz * iyz);
        Properties {
            area,
            centroid,
            iy,
            iz,
            iyz,
            principal: [mean + radius, mean - radius],
            angle: math::atan2(iyz, half) / 2.0,
        }
    }

    /// Least and greatest stress of the gross concrete under `[axial, My, Mz]` about the
    /// origin, Pa, if it stayed elastic and without cracks. Tension is positive.
    pub fn elastic_stresses(&self, [axial, my, mz]: [Real; 3]) -> [Real; 2] {
        let p = self.properties();
        let [y, z] = p.centroid;
        // ∫σz dA and −∫σy dA about the centroid.
        let (my, mz) = (my - axial * z, mz + axial * y);
        let det = p.iy * p.iz - p.iyz * p.iyz;
        let along_y = -(mz * p.iy + my * p.iyz) / det;
        let along_z = (my * p.iz + mz * p.iyz) / det;
        let corners = self.loops[0].iter();
        let stresses =
            corners.map(|c| axial / p.area + along_y * (c[0] - y) + along_z * (c[1] - z));
        stresses.fold([Real::INFINITY, Real::NEG_INFINITY], |[least, most], s| {
            [least.min(s), most.max(s)]
        })
    }

    /// Oriented sides, with the concrete on their left.
    pub(super) fn edges(&self) -> impl Iterator<Item = ([Real; 2], [Real; 2])> + '_ {
        self.loops.iter().flat_map(|l| edges(l))
    }

    fn push(&mut self, mut points: Vec<[Real; 2]>, counterclockwise: bool) -> EResult<()> {
        if points.len() < 3 {
            return Err(invalid("A polygon needs at least three points."));
        }
        for value in points.iter().flatten() {
            finite(*value, "polygon coordinate (m)")?;
        }
        let area = first_moments(&points, points[0])[0];
        let size = points
            .iter()
            .flat_map(|p| [p[0] - points[0][0], p[1] - points[0][1]])
            .fold(0.0, |m: Real, v| m.max(v.abs()));
        if area.abs() <= 1e-12 * size * size {
            return Err(invalid("A polygon needs some area."));
        }
        if (area > 0.0) != counterclockwise {
            points.reverse();
        }
        self.loops.push(points);
        let all: Vec<_> = self.edges().collect();
        for (i, (a, b)) in all.iter().enumerate() {
            for (c, d) in &all[i + 1..] {
                if cross(*a, *b, *c, *d) {
                    return Err(invalid("The sides of a section cannot cross."));
                }
            }
        }
        Ok(())
    }
}
