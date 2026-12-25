//! Forces in a pile cap, for whoever checks its strength.
//!
//! - [`Cap::section`]: shear and moment on a vertical section, such as the face of a column for
//!   bending, or a line at some distance of it for shear.
//! - [`Cap::inside`]: what the part inside a closed perimeter leaves to it, for punching around the
//!   column or around a pile.
//! - [`struts`]: struts and ties in space for caps of two, three, and four piles, which are too
//!   deep for bending theory.
//!
//! Columns and piles are [`Patch`]es that press on the cap, with their forces spread evenly over
//! their area: a pile that the section cuts counts by the part of it beyond the section. The cap is
//! a flat plate; no strength, distance, or factor is chosen here.
//!
//! Axes as in [`group`](super::group): `z` up, and moments by the right-hand rule. The forces of a
//! pile are its [`on_cap`](super::group::PileForces::on_cap).
use super::check::{finite, invalid, non_negative, positive};
use super::group::Load;
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::TAU;

/// Point in plan, m.
pub type Point = [Real; 2];

/// Sides of the regular polygon that stands for a circle, with its same area.
const SIDES: u32 = 360;

/// Plan of a column or pile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    /// Rectangle.
    Rectangle {
        /// Sides, m.
        size: [Real; 2],
        /// Angle of the first side from `x` toward `y`, rad.
        angle: Real,
    },
    /// Circle, m.
    Circle {
        /// Diameter.
        diameter: Real,
    },
}

impl Shape {
    /// Area, m², of the largest part of it that is symmetric about a point `offset` from its
    /// center: all of it at the center, and none out of it.
    fn seat(&self, offset: Point) -> EResult<Real> {
        for value in offset {
            finite(value, "eccentricity (m)")?;
        }
        Ok(match *self {
            Self::Circle { diameter } => {
                let radius = 0.5 * positive(diameter, "diameter (m)")?;
                let away = math::hypot(offset[0], offset[1]);
                if away >= radius {
                    return Ok(0.0);
                }
                // Two equal circles with their centers at twice that distance.
                let half = math::sqrt(radius * radius - away * away);
                2.0 * radius * radius * math::atan2(half, away) - 2.0 * away * half
            }
            Self::Rectangle { size, angle } => {
                let (sin, cos) = math::sin_cos(finite(angle, "angle of a rectangle (rad)")?);
                let own = [
                    offset[0] * cos + offset[1] * sin,
                    offset[1] * cos - offset[0] * sin,
                ];
                let mut area = 1.0;
                for (side, away) in size.into_iter().zip(own) {
                    positive(side, "side of a rectangle (m)")?;
                    area *= (side - 2.0 * away.abs()).max(0.0);
                }
                area
            }
        })
    }

    /// Width across a horizontal direction, m; none without a direction.
    fn width(&self, along: Point) -> Real {
        let length = math::hypot(along[0], along[1]);
        if length <= 0.0 {
            return 0.0;
        }
        match *self {
            Self::Circle { diameter } => diameter,
            Self::Rectangle { size, angle } => {
                let (sin, cos) = math::sin_cos(angle);
                let x = (along[0] * cos + along[1] * sin) / length;
                let y = (along[1] * cos - along[0] * sin) / length;
                size[0] * y.abs() + size[1] * x.abs()
            }
        }
    }

    /// Convex outline around a center, counterclockwise, with every face `out` metres further out:
    /// the shape itself, or a control perimeter around it. `rounded` gives arcs at the corners of
    /// a rectangle.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for sizes that are not positive or
    /// a negative distance.
    pub fn outline(&self, center: Point, out: Real, rounded: bool) -> EResult<Vec<Point>> {
        for value in center {
            finite(value, "center (m)")?;
        }
        non_negative(out, "distance to the perimeter (m)")?;
        match *self {
            Self::Circle { diameter } => {
                let radius = 0.5 * positive(diameter, "diameter (m)")? + out;
                Ok(arc(center, radius, 0.0, SIDES))
            }
            Self::Rectangle { size, angle } => {
                finite(angle, "angle of a rectangle (rad)")?;
                for side in size {
                    positive(side, "side of a rectangle (m)")?;
                }
                let (sin, cos) = math::sin_cos(angle);
                let place = |x: Real, y: Real| {
                    [center[0] + x * cos - y * sin, center[1] + x * sin + y * cos]
                };
                let mut points = Vec::new();
                for (quarter, [sx, sy]) in [[1.0, 1.0], [-1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]]
                    .into_iter()
                    .enumerate()
                {
                    let (x, y) = (0.5 * sx * size[0], 0.5 * sy * size[1]);
                    if rounded && out > 0.0 {
                        let from = angle + 0.25 * TAU * quarter as Real;
                        let corner = place(x, y);
                        let steps = SIDES / 4;
                        for i in 0..=steps {
                            let turn = from + 0.25 * TAU * Real::from(i) / Real::from(steps);
                            let (s, c) = math::sin_cos(turn);
                            points.push([corner[0] + out * c, corner[1] + out * s]);
                        }
                    } else {
                        points.push(place(x + sx * out, y + sy * out));
                    }
                }
                Ok(points)
            }
        }
    }
}

/// Regular polygon with the area of a circle.
fn arc(center: Point, radius: Real, from: Real, sides: u32) -> Vec<Point> {
    let n = Real::from(sides);
    let radius = radius * math::sqrt(TAU / n / math::sin(TAU / n));
    (0..sides)
        .map(|i| {
            let (s, c) = math::sin_cos(from + TAU * Real::from(i) / n);
            [center[0] + radius * c, center[1] + radius * s]
        })
        .collect()
}

/// Column or pile with its forces on the cap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patch {
    /// Center in plan, m.
    pub center: Point,
    /// Height of the point where its forces act, m, from any level that is the same for all.
    pub level: Real,
    /// Plan.
    pub shape: Shape,
    /// Forces on the cap, and moments about its center at that level.
    pub load: Load,
}

/// Cap with everything that presses on it.
#[derive(Clone, Debug, PartialEq)]
pub struct Cap {
    /// Convex outline, m, in either sense.
    outline: Vec<Point>,
    /// Weight per area, Pa.
    weight: Real,
    patches: Vec<Patch>,
}

/// What a cut keeps of a cap, which does not depend on the loads: areas, or fractions of them, and
/// their centroids.
#[derive(Clone, Debug, PartialEq)]
struct Kept {
    plate: Option<(Real, Point)>,
    patches: Vec<Option<(Real, Point)>>,
}

/// Vertical section of a cap, by [`Cap::cut_section`].
#[derive(Clone, Debug, PartialEq)]
pub struct SectionCut {
    about: [Real; 3],
    normal: Point,
    width: Real,
    kept: Kept,
}

/// Closed perimeter in a cap, by [`Cap::cut_perimeter`].
#[derive(Clone, Debug, PartialEq)]
pub struct PerimeterCut {
    about: [Real; 3],
    kept: Kept,
}

/// Forces on a vertical section, from the part beyond it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Section {
    /// Vertical force of the part beyond on the rest, N, positive upward.
    pub shear: Real,
    /// Moment about the middle of the section, N·m, positive when it pulls at the bottom.
    pub moment: Real,
    /// Horizontal force along the normal, N, positive when it pulls.
    pub axial: Real,
    /// Width of the cap at the section, m.
    pub width: Real,
}

/// Area of a polygon, positive if it is counterclockwise, and its first moments.
fn moments(polygon: &[Point]) -> [Real; 3] {
    let Some(&[x0, y0]) = polygon.first() else {
        return [0.0; 3];
    };
    // From a point of its own, so that far polygons keep their digits.
    let mut sums = [0.0; 3];
    for (i, a) in polygon.iter().enumerate() {
        let b = polygon[(i + 1) % polygon.len()];
        let (a, b) = ([a[0] - x0, a[1] - y0], [b[0] - x0, b[1] - y0]);
        let c = a[0] * b[1] - a[1] * b[0];
        sums[0] += c / 2.0;
        sums[1] += c * (a[0] + b[0]) / 6.0;
        sums[2] += c * (a[1] + b[1]) / 6.0;
    }
    [sums[0], sums[1] + x0 * sums[0], sums[2] + y0 * sums[0]]
}

/// Part of a convex polygon where `normal·(p − point) ≥ 0`.
fn beyond(polygon: &[Point], point: Point, normal: Point) -> Vec<Point> {
    let side = |p: Point| normal[0] * (p[0] - point[0]) + normal[1] * (p[1] - point[1]);
    let mut kept = Vec::with_capacity(polygon.len() + 1);
    for (i, &a) in polygon.iter().enumerate() {
        let b = polygon[(i + 1) % polygon.len()];
        let (fa, fb) = (side(a), side(b));
        if fa >= 0.0 {
            kept.push(a);
        }
        if (fa > 0.0 && fb < 0.0) || (fa < 0.0 && fb > 0.0) {
            let t = fa / (fa - fb);
            kept.push([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]);
        }
    }
    kept
}

/// Checks a convex polygon and gives it counterclockwise.
fn convex(mut polygon: Vec<Point>, what: &str) -> EResult<Vec<Point>> {
    for value in polygon.iter().flatten() {
        finite(*value, what)?;
    }
    if moments(&polygon)[0] < 0.0 {
        polygon.reverse();
    }
    let n = polygon.len();
    let mut turn = 0.0;
    let mut bent = n < 3 || moments(&polygon)[0] <= 0.0;
    for i in 0..n {
        let (a, b, c) = (polygon[i], polygon[(i + 1) % n], polygon[(i + 2) % n]);
        let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - b[0], c[1] - b[1]]);
        let cross = u[0] * v[1] - u[1] * v[0];
        let size = math::hypot(u[0], u[1]) * math::hypot(v[0], v[1]);
        bent |= size == 0.0 || cross < -1e-9 * size;
        turn += math::atan2(cross, u[0] * v[0] + u[1] * v[1]);
    }
    // A polygon that crosses itself turns more than once.
    if bent || turn > 1.5 * TAU {
        return Err(invalid(format!(
            "{what} must be a convex polygon with area and without repeated points."
        )));
    }
    Ok(polygon)
}

impl Cap {
    /// `weight` is that of the cap and of the ground on it, per area, Pa.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite. `ENG-E-0010` for an outline that is not
    /// convex, a negative weight, or sizes that are not positive.
    pub fn new(outline: Vec<Point>, weight: Real, patches: Vec<Patch>) -> EResult<Self> {
        let outline = convex(outline, "the outline of the cap (m)")?;
        non_negative(weight, "weight of the cap (Pa)")?;
        for patch in &patches {
            patch.shape.outline(patch.center, 0.0, false)?;
            finite(patch.level, "level of a load (m)")?;
            for value in patch.load.force.into_iter().chain(patch.load.moment) {
                finite(value, "load on the cap")?;
            }
        }
        Ok(Self {
            outline,
            weight,
            patches,
        })
    }

    /// The same cap under other loads, one for each patch, and another weight.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for a negative weight or another
    /// number of loads.
    pub fn with_loads(&self, weight: Real, loads: &[Load]) -> EResult<Self> {
        non_negative(weight, "weight of the cap (Pa)")?;
        if loads.len() != self.patches.len() {
            return Err(invalid("give one load for each patch of the cap."));
        }
        let mut cap = self.clone();
        cap.weight = weight;
        for (patch, load) in cap.patches.iter_mut().zip(loads) {
            for value in load.force.into_iter().chain(load.moment) {
                finite(value, "load on the cap")?;
            }
            patch.load = *load;
        }
        Ok(cap)
    }

    /// Part of the cap that `cut` keeps.
    fn keep(&self, cut: impl Fn(&[Point]) -> Vec<Point>) -> EResult<Kept> {
        let place = |polygon: &[Point]| {
            let [area, x, y] = moments(&cut(polygon));
            (area > 0.0).then(|| (area, [x / area, y / area]))
        };
        let mut patches = Vec::with_capacity(self.patches.len());
        for patch in &self.patches {
            let outline = patch.shape.outline(patch.center, 0.0, false)?;
            let [whole, _, _] = moments(&outline);
            patches.push(place(&outline).map(|(area, at)| ((area / whole).min(1.0), at)));
        }
        Ok(Kept {
            plate: place(&self.outline),
            patches,
        })
    }

    /// Forces of a part of the cap, about a point at a level: the weight on it, and each patch by
    /// the fraction of its area that it keeps.
    fn part(&self, about: [Real; 3], kept: &Kept) -> EResult<Load> {
        if kept.patches.len() != self.patches.len() {
            return Err(invalid("the cut belongs to a cap with other patches."));
        }
        let mut total = Load {
            force: [0.0; 3],
            moment: [0.0; 3],
        };
        let mut add = |at: [Real; 3], force: [Real; 3], moment: [Real; 3]| {
            let r = [at[0] - about[0], at[1] - about[1], at[2] - about[2]];
            let turned = [
                r[1] * force[2] - r[2] * force[1],
                r[2] * force[0] - r[0] * force[2],
                r[0] * force[1] - r[1] * force[0],
            ];
            for i in 0..3 {
                total.force[i] += force[i];
                total.moment[i] += turned[i] + moment[i];
            }
        };
        if let Some((area, [x, y])) = kept.plate {
            add([x, y, about[2]], [0.0, 0.0, -self.weight * area], [0.0; 3]);
        }
        for (patch, kept) in self.patches.iter().zip(&kept.patches) {
            if let Some((fraction, [x, y])) = kept {
                add(
                    [*x, *y, patch.level],
                    patch.load.force.map(|f| fraction * f),
                    patch.load.moment.map(|m| fraction * m),
                );
            }
        }
        for value in total.force.into_iter().chain(total.moment) {
            finite(value, "forces in the cap")?;
        }
        Ok(total)
    }

    /// Everything on the cap, about a point at a level. It is zero when the cap is in equilibrium,
    /// and the forces of [`Self::section`] are then the same from both sides.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite.
    pub fn out_of_balance(&self, about: [Real; 3]) -> EResult<Load> {
        for value in about {
            finite(value, "point (m)")?;
        }
        self.part(about, &self.keep(<[Point]>::to_vec)?)
    }

    /// Forces on the vertical section through `point`, from what lies on the side of `normal`.
    /// `level` is the height of the middle of the section, on the same scale as the patches.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for a normal without length or a
    /// section that misses the cap.
    pub fn section(&self, point: Point, normal: Point, level: Real) -> EResult<Section> {
        self.cut_section(point, normal, level)?.forces(self)
    }

    /// The cut of [`Self::section`], to use it with the loads of [`Self::with_loads`].
    ///
    /// # Errors
    /// Those of [`Self::section`].
    pub fn cut_section(&self, point: Point, normal: Point, level: Real) -> EResult<SectionCut> {
        for value in point.into_iter().chain(normal) {
            finite(value, "line of the section")?;
        }
        finite(level, "level of the section (m)")?;
        let length = positive(math::hypot(normal[0], normal[1]), "normal of the section")?;
        let n = normal.map(|v| v / length);
        let along = [-n[1], n[0]];
        let mut ends = [Real::INFINITY, Real::NEG_INFINITY];
        for (i, &a) in self.outline.iter().enumerate() {
            let b = self.outline[(i + 1) % self.outline.len()];
            let side = |p: Point| n[0] * (p[0] - point[0]) + n[1] * (p[1] - point[1]);
            let place = |p: Point| along[0] * p[0] + along[1] * p[1];
            let (fa, fb) = (side(a), side(b));
            if fa * fb < 0.0 {
                let t = fa / (fa - fb);
                let at = place(a) + t * (place(b) - place(a));
                ends = [ends[0].min(at), ends[1].max(at)];
            }
            if fa == 0.0 {
                ends = [ends[0].min(place(a)), ends[1].max(place(a))];
            }
        }
        if ends[1] <= ends[0] {
            return Err(invalid("the section does not cut the cap."));
        }
        Ok(SectionCut {
            about: [point[0], point[1], level],
            normal: n,
            width: ends[1] - ends[0],
            kept: self.keep(|p| beyond(p, point, n))?,
        })
    }

    /// Forces of everything inside a convex closed perimeter, about a point at a level: what the
    /// section around it carries to the rest of the cap. Around a column that presses, the
    /// vertical force is negative; around a pile, positive.
    ///
    /// For a perimeter that runs out to an edge of the cap, give a polygon that goes past it.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for a perimeter that is not
    /// convex.
    pub fn inside(&self, perimeter: Vec<Point>, about: [Real; 3]) -> EResult<Load> {
        self.cut_perimeter(perimeter, about)?.forces(self)
    }

    /// The cut of [`Self::inside`], to use it with the loads of [`Self::with_loads`].
    ///
    /// # Errors
    /// Those of [`Self::inside`].
    pub fn cut_perimeter(&self, perimeter: Vec<Point>, about: [Real; 3]) -> EResult<PerimeterCut> {
        let perimeter = convex(perimeter, "the control perimeter (m)")?;
        for value in about {
            finite(value, "point (m)")?;
        }
        let kept = self.keep(|polygon| {
            let mut left = polygon.to_vec();
            for (i, &a) in perimeter.iter().enumerate() {
                let b = perimeter[(i + 1) % perimeter.len()];
                left = beyond(&left, a, [a[1] - b[1], b[0] - a[0]]);
            }
            left
        })?;
        Ok(PerimeterCut { about, kept })
    }
}

impl SectionCut {
    /// Forces on the section under the loads of a cap.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for a cap with other patches.
    pub fn forces(&self, cap: &Cap) -> EResult<Section> {
        let (load, n) = (cap.part(self.about, &self.kept)?, self.normal);
        Ok(Section {
            shear: load.force[2],
            // The moment that lifts the part beyond turns from the normal toward z.
            moment: load.moment[0] * n[1] - load.moment[1] * n[0],
            axial: load.force[0] * n[0] + load.force[1] * n[1],
            width: self.width,
        })
    }
}

impl PerimeterCut {
    /// Forces inside the perimeter under the loads of a cap.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for a cap with other patches.
    pub fn forces(&self, cap: &Cap) -> EResult<Load> {
        cap.part(self.about, &self.kept)
    }
}

/// Which piles the ties of a cap of four join.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ties {
    /// Along the sides as much as equilibrium allows. With equal reactions the diagonals have no
    /// force; otherwise one of them keeps a little.
    Sides,
    /// Every pile with every other, diagonals too.
    AllPairs,
}

/// Strut from the column to a pile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strut {
    /// Upper node in plan, m.
    pub top: Point,
    /// Compression, N.
    pub force: Real,
    /// Angle with the horizontal, rad.
    pub angle: Real,
}

/// Tie between two piles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tie {
    /// Piles that it joins.
    pub piles: [usize; 2],
    /// Tension, N. The struts between their upper nodes have the same force in compression.
    pub force: Real,
}

/// Struts and ties of a cap.
#[derive(Clone, Debug, PartialEq)]
pub struct Struts {
    /// Where the resultant of the piles meets the column, m.
    pub center: Point,
    /// One for each pile, in their order.
    pub struts: Vec<Strut>,
    /// Ties at the bottom.
    pub ties: Vec<Tie>,
}

/// Largest compression that the struts of a cap give to the concrete, Pa.
#[derive(Clone, Debug, PartialEq)]
pub struct CapStresses {
    /// Along each strut, at its pile and at the column.
    pub struts: Vec<[Real; 2]>,
    /// Pressure of each pile.
    pub piles: Vec<Real>,
    /// Pressure of the column.
    pub column: Real,
}

impl Struts {
    /// Stresses of the struts and nodes, with the center and shape of each pile, in their order,
    /// and of the column.
    ///
    /// A strut leaves its pile with the area that the pile and `tie_height`, the height of
    /// concrete that the ties grip, m, show in its direction: `A sin θ + b h cos θ`, where `b` is
    /// the width of the pile across the strut. At the column, the pressure is even on the part of
    /// it whose center is the resultant, and each strut takes a share of that area as large as
    /// its share of the load; the height of that node does not count, which is on the safe side.
    /// A stress is infinite where the resultant leaves the column.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for another number of piles, sizes
    /// that are not positive, or a negative height.
    pub fn stresses(
        &self,
        piles: &[(Point, Shape)],
        column: (Point, Shape),
        tie_height: Real,
    ) -> EResult<CapStresses> {
        if piles.len() != self.struts.len() {
            return Err(invalid("the struts need the shape of each of their piles."));
        }
        non_negative(tie_height, "height of the ties (m)")?;
        let total: Real = self.struts.iter().map(Strut::reaction).sum();
        let away = [0, 1].map(|i| self.center[i] - column.0[i]);
        let seat = column.1.seat(away)?;
        let over = |force: Real, area: Real| if force > 0.0 { force / area } else { 0.0 };
        let mut struts = Vec::with_capacity(piles.len());
        let mut pressures = Vec::with_capacity(piles.len());
        for (strut, (at, shape)) in self.struts.iter().zip(piles) {
            let (sin, cos) = math::sin_cos(strut.angle);
            let area = shape.seat([0.0; 2])?;
            let out = [0, 1].map(|i| at[i] - strut.top[i]);
            let width = shape.width(out);
            let reaction = strut.reaction();
            struts.push([
                over(strut.force, area * sin + width * tie_height * cos),
                over(strut.force, seat * reaction / total * sin),
            ]);
            pressures.push(over(reaction, area));
        }
        Ok(CapStresses {
            struts,
            piles: pressures,
            column: over(total, seat),
        })
    }
}

impl Strut {
    /// Vertical reaction of its pile, N.
    fn reaction(&self) -> Real {
        self.force * math::sin(self.angle)
    }
}

/// Struts and ties in space of a cap of two, three, or four piles, for a single column.
///
/// `piles` are their centers and vertical reactions, m and N, without the weight of the cap.
/// `height` is the distance between the ties and the upper nodes, m. The struts start from the
/// resultant of the reactions, which is where the column presses with its moments; `spread` moves
/// the upper node of each strut toward its pile by that fraction of the way, from 0 for a single
/// node to below 1, to count with the size of the column.
///
/// With reactions `R` at `p`, the tie between two piles that balances everything is
/// `Rᵢ·Rⱼ·|pᵢ − pⱼ|·(1 − spread)/(height·ΣR)`. With two and three piles it is the only solution.
/// With four there is one more unknown, which [`Ties`] decides; any choice is in equilibrium, and
/// safe if the ties can stretch.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite. `ENG-E-0010` for another number of piles, a pile
/// that pulls, two piles at the same point, a height that is not positive, a spread outside
/// `[0, 1)`, or [`Ties::Sides`] with four piles that are not the corners of a convex polygon.
pub fn struts(piles: &[(Point, Real)], height: Real, spread: Real, ties: Ties) -> EResult<Struts> {
    let n = piles.len();
    if !(2..=4).contains(&n) {
        return Err(invalid(format!(
            "struts and ties are for caps of two, three, or four piles, not {n}; use sections for the others."
        )));
    }
    positive(height, "height between the nodes (m)")?;
    non_negative(spread, "spread of the upper nodes")?;
    if spread >= 1.0 {
        return Err(invalid("the spread of the upper nodes must be below 1."));
    }
    let mut total = 0.0;
    let mut center = [0.0; 2];
    for (i, &([x, y], reaction)) in piles.iter().enumerate() {
        finite(x, "position of a pile (m)")?;
        finite(y, "position of a pile (m)")?;
        if finite(reaction, "reaction of a pile (N)")? < 0.0 {
            return Err(invalid(format!(
                "pile {i} pulls, and struts from the column only push; check the top of the cap in bending."
            )));
        }
        total += reaction;
        center = [center[0] + reaction * x, center[1] + reaction * y];
    }
    positive(total, "sum of the reactions (N)")?;
    let center = center.map(|sum| sum / total);
    let struts = piles
        .iter()
        .map(|&([x, y], reaction)| {
            let top = [
                center[0] + spread * (x - center[0]),
                center[1] + spread * (y - center[1]),
            ];
            let out = math::hypot(x - top[0], y - top[1]);
            Strut {
                top,
                force: reaction * math::hypot(out, height) / height,
                angle: math::atan2(height, out),
            }
        })
        .collect();
    let mut pairs: Vec<([usize; 2], Real)> = Vec::new();
    for i in 0..n {
        for j in i + 1..n {
            let force = piles[i].1 * piles[j].1 / total * (1.0 - spread) / height;
            pairs.push(([i, j], force));
        }
    }
    if n == 4 && ties == Ties::Sides {
        let points: Vec<Point> = piles.iter().map(|pile| pile.0).collect();
        let free = own_stress(&points)?;
        // The diagonals join the piles with the same sign; the sides, those with opposite ones.
        let ratio = pairs
            .iter()
            .filter(|([i, j], _)| free[*i] * free[*j] > 0.0)
            .map(|([i, j], force)| force / (free[*i] * free[*j]))
            .fold(Real::INFINITY, Real::min);
        for ([i, j], force) in &mut pairs {
            let after = *force - ratio * free[*i] * free[*j];
            // One diagonal is left without force; clear what rounding leaves.
            *force = if after.abs() <= 1e-12 * force.abs() {
                0.0
            } else {
                after
            };
        }
    }
    let ties = pairs
        .into_iter()
        .map(|([i, j], density)| {
            let ([a, b], [c, d]) = (piles[i].0, piles[j].0);
            let length = positive(math::hypot(c - a, d - b), "distance between piles (m)")?;
            Ok(Tie {
                piles: [i, j],
                force: finite(density * length, "tie (N)")?,
            })
        })
        .collect::<EResult<Vec<_>>>()?;
    Ok(Struts {
        center,
        struts,
        ties,
    })
}

/// Weights `w` of four points with `Σw = 0` and `Σw·p = 0`: forces per length `wᵢ·wⱼ` between them
/// balance on their own. Two are positive and two negative when the points are convex.
fn own_stress(p: &[Point]) -> EResult<[Real; 4]> {
    let area = |a: Point, b: Point, c: Point| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let free = [
        area(p[1], p[2], p[3]),
        -area(p[0], p[2], p[3]),
        area(p[0], p[1], p[3]),
        -area(p[0], p[1], p[2]),
    ];
    let largest = free.iter().fold(0.0, |m: Real, w| m.max(w.abs()));
    let free = free.map(|w| w / largest);
    let count = |sign: Real| free.iter().filter(|&&w| w * sign > 1e-9).count();
    if largest.is_nan() || largest <= 0.0 || count(1.0) != 2 || count(-1.0) != 2 {
        return Err(invalid(
            "ties along the sides need four piles at the corners of a convex polygon; use all the pairs.",
        ));
    }
    Ok(free)
}
