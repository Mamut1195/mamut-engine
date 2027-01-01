//! Rigid footing under several columns, and the beam analysis that it shares with the straps:
//! shear and moment on sections normal to a direction, with their exact extremes.
use super::{
    finite, geometry, invalid, Contact, Line, Load, NoEquilibrium, Plan, Plane, Point, Pressure,
};
use engine_core::math;
use engine_core::{EResult, Real};

/// Lengths closer than this times the length of the beam are the same section, and moments
/// smaller than this times the loads by that length are rounding.
const SAME: Real = 1e-9;

/// A column on a footing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Column {
    /// What it puts on the footing at the level of the base; `about` is the center of the
    /// column. One column may pull (`n < 0`) if the others hold the footing down.
    pub load: Load,
    /// Half of its size along the sides `b` and `l` of the footing, m. Zero takes the forces at
    /// its axis instead of its faces.
    pub half: [Real; 2],
}

/// Side of a [`Plan::rectangle`]. Sections are normal to it and cross the whole footing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// Along the side `b`.
    B,
    /// Along the side `l`, 90° from `b` toward the left.
    L,
}

/// Shear and bending moment on a whole section.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Forces {
    /// Upward force on the part before the section, N; it is the slope of the moment.
    pub shear: Real,
    /// Bending moment, N·m; positive stretches the bottom face, the one on the ground.
    pub moment: Real,
}

/// Forces on both sides of a section. They differ only at the center of a column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Section {
    /// Just before the section.
    pub before: Forces,
    /// Just after it.
    pub after: Forces,
}

/// Largest value and where it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Peak {
    /// Position of the section, m.
    pub at: Real,
    /// Shear, N, or moment, N·m, with its sign.
    pub value: Real,
}

/// Governing moments outside the columns, their faces included.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bending {
    /// Largest positive moment, which stretches the bottom face; `None` if there is none.
    pub bottom: Option<Peak>,
    /// Most negative moment, which stretches the top face; `None` if there is none.
    pub top: Option<Peak>,
}

/// Rigid combined or strip footing under several columns, in equilibrium with the ground.
///
/// The load is that of the columns plus `weight`, a uniform load per area: the weight of the
/// footing and what is on it, less the pressure of the water. [`Plan::contact`] gives the
/// pressure, with uplift if there is any.
///
/// # Sections and signs
/// A section is normal to one [`Side`] and takes the whole width. Its position goes from 0 to
/// the length of the side, in the direction of the side ([`Combined::position`]). The shear is
/// the upward force on the part before the section, and the moment is positive when it
/// stretches the bottom face, so shear is the slope of the moment. At the center of a column
/// the shear falls by `n`, and the moment rises by the moment of the column that presses the
/// part after it.
///
/// # Columns
/// Each column acts at its center, and the governing values leave out the sections inside the
/// columns. At a face, equilibrium gives the same forces however the column spreads its load
/// inside, so nothing is assumed about it. The moment under the column can be larger than at
/// its faces. Leaving it out is right for a column cast with the footing, which is much deeper
/// there, and unsafe for a flexible base plate or masonry: give those a smaller `half`, or zero,
/// which is on the safe side.
///
/// Columns whose projections on the side overlap or touch count as one, from the first face to
/// the last.
///
/// # Limits
/// The forces are totals over the width. They do not say how the moment concentrates near each
/// column: along the short side of a long footing, the caller must share the moment in bands
/// around the columns, because the average over the whole length is unsafe.
///
/// ```
/// use engine_geo::footing::*;
/// // 6 m × 2 m, 600 kN at 1 m and 900 kN at 13/3 m: the resultant is at the center, 250 kN/m.
/// let plan = Plan::rectangle(6.0, 2.0, [3.0, 0.0], 0.0)?;
/// let column = |n, x, half| Column {
///     load: Load { n, mx: 0.0, my: 0.0, about: [x, 0.0] },
///     half: [half, half],
/// };
/// let columns = [column(600e3, 1.0, 0.2), column(900e3, 13.0 / 3.0, 0.25)];
/// let Ok(footing) = Combined::new(&plan, &columns, 0.0)? else { panic!() };
/// // The shear is zero at 600/250 m, where the top is stretched by 250·2.4²/2 − 600·1.4.
/// let top = footing.bending(Side::B)?.top.unwrap();
/// assert!((top.at - 2.4).abs() < 1e-9);
/// assert!((top.value + 120e3).abs() < 1e-3);
/// # Ok::<(), engine_core::EngineError>(())
/// ```
#[derive(Clone, Debug)]
pub struct Combined {
    pressure: Pressure,
    beams: [Beam; 2],
}

impl Combined {
    /// Solves the contact pressure under all the columns and `weight`, Pa, or says why there is
    /// none. `weight` is negative when the water pushes more than the weight.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for a plan not made by
    /// [`Plan::rectangle`], no columns, negative sizes, or a column that is not inside the
    /// footing; and those of [`Plan::contact`].
    pub fn new(
        plan: &Plan,
        columns: &[Column],
        weight: Real,
    ) -> EResult<Result<Self, NoEquilibrium>> {
        if columns.is_empty() {
            return Err(invalid("Combined footing: give at least one column."));
        }
        let sides = sides(plan)?;
        finite(weight, "weight less water (Pa)")?;
        let about = plan.centroid();
        let mut total = Load {
            n: weight * plan.area(),
            mx: 0.0,
            my: 0.0,
            about,
        };
        for column in columns {
            check_column(column, &sides)?;
            let load = column.load;
            total.n += load.n;
            total.mx += load.mx - load.n * (load.about[1] - about[1]);
            total.my += load.my + load.n * (load.about[0] - about[0]);
        }
        let pressure = match plan.contact(total)? {
            Contact::Pressed(pressure) => pressure,
            Contact::NoEquilibrium(why) => return Ok(Err(why)),
        };
        let beam = |i: usize| {
            let SideAxis {
                start,
                axis,
                length,
            } = sides[i];
            let loads = columns
                .iter()
                .map(|c| Applied::new(&c.load, start, axis, c.half[i]));
            Beam::new(
                start,
                axis,
                [0.0, length],
                vec![Ground::new(plan, pressure.plane, weight)],
                loads.collect(),
                Hung::default(),
            )
        };
        Ok(Ok(Self {
            pressure,
            beams: [beam(0), beam(1)],
        }))
    }

    /// Pressure of the ground under all the loads, the weight included.
    pub fn pressure(&self) -> &Pressure {
        &self.pressure
    }

    /// Position along a side of a point of the plan, m, from the start of the side.
    pub fn position(&self, side: Side, point: Point) -> Real {
        self.beam(side).position(point)
    }

    /// Forces on the section at a position, m, inside the columns too.
    ///
    /// # Errors
    /// `ENG-E-0008` for a position that is not finite, and `ENG-E-0010` outside the footing.
    pub fn section(&self, side: Side, at: Real) -> EResult<Section> {
        self.beam(side).section(at)
    }

    /// Largest moments outside the columns: at their faces or where the shear is zero.
    ///
    /// # Errors
    /// `ENG-E-0008` if the loads overflow.
    pub fn bending(&self, side: Side) -> EResult<Bending> {
        self.beam(side).bending()
    }

    /// Shear of largest magnitude on the sections at `distance`, m, or more from the faces of
    /// the columns, or `None` if there are none. Between two columns closer than twice that
    /// distance no section is that far from both: it takes those between the points at
    /// `distance` from each face, and all the clear gap if it is shorter than `distance`. This
    /// is on the safe side.
    ///
    /// # Errors
    /// `ENG-E-0008` for a distance that is not finite, and `ENG-E-0010` for a negative one.
    pub fn shear(&self, side: Side, distance: Real) -> EResult<Option<Peak>> {
        self.beam(side).shear(distance)
    }

    fn beam(&self, side: Side) -> &Beam {
        match side {
            Side::B => &self.beams[0],
            Side::L => &self.beams[1],
        }
    }
}

/// Side of a rectangle: the middle of the edge where it starts, its unit vector and its length.
#[derive(Clone, Copy)]
pub(super) struct SideAxis {
    pub start: Point,
    pub axis: Point,
    pub length: Real,
}

pub(super) fn sides(plan: &Plan) -> EResult<[SideAxis; 2]> {
    let Some(r) = plan.rectangle else {
        return Err(invalid(
            "Footing with columns: its plan must be made by Plan::rectangle.",
        ));
    };
    let side = |axis: Point, length: Real| SideAxis {
        start: [
            r.center[0] - axis[0] * length / 2.0,
            r.center[1] - axis[1] * length / 2.0,
        ],
        axis,
        length,
    };
    Ok([side(r.axis, r.b), side([-r.axis[1], r.axis[0]], r.l)])
}

pub(super) fn check_column(column: &Column, sides: &[SideAxis; 2]) -> EResult<()> {
    column.load.check()?;
    for (side, half) in sides.iter().zip(column.half) {
        if finite(half, "half size of a column (m)")? < 0.0 {
            return Err(invalid("Footing: the size of a column is negative."));
        }
        let at = along(column.load.about, side.start, side.axis);
        let slack = SAME * side.length;
        if at - half < -slack || at + half > side.length + slack {
            return Err(invalid(
                "Footing: a column is not inside the plan; move it or enlarge the footing.",
            ));
        }
    }
    Ok(())
}

fn along(point: Point, origin: Point, axis: Point) -> Real {
    (point[0] - origin[0]) * axis[0] + (point[1] - origin[1]) * axis[1]
}

/// Ground pressure under a footing, the positive part of `plane`, and the uniform load on it.
#[derive(Clone, Debug)]
pub(super) struct Ground {
    plan: Plan,
    weight: Real,
    plane: Plane,
}

impl Ground {
    pub fn new(plan: &Plan, plane: Plane, weight: Real) -> Self {
        Self {
            plan: plan.clone(),
            weight,
            plane,
        }
    }
}

/// Column, or another beam that joins this one, seen along the beam.
#[derive(Clone, Copy, Debug)]
pub(super) struct Applied {
    pub at: Real,
    /// Half of the column; `None` for a beam, which has no faces where the forces are taken.
    pub half: Option<Real>,
    /// Downward.
    pub force: Real,
    /// Positive presses the part after it.
    pub moment: Real,
}

impl Applied {
    pub fn new(load: &Load, origin: Point, axis: Point, half: Real) -> Self {
        Self {
            at: along(load.about, origin, axis),
            half: Some(half),
            force: load.n,
            moment: load.my * axis[0] - load.mx * axis[1],
        }
    }
}

/// Uniform load down on a stretch of the beam.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Hung {
    pub from: Real,
    pub to: Real,
    /// N/m.
    pub weight: Real,
}

/// Stretch without columns; `faces` says which ends are faces of a column.
struct Gap {
    from: Real,
    to: Real,
    faces: [bool; 2],
}

/// Free beam along `axis` that columns push down and the ground pushes up.
#[derive(Clone, Debug)]
pub(super) struct Beam {
    origin: Point,
    axis: Point,
    ends: [Real; 2],
    grounds: Vec<Ground>,
    loads: Vec<Applied>,
    hung: Hung,
}

impl Beam {
    pub fn new(
        origin: Point,
        axis: Point,
        ends: [Real; 2],
        grounds: Vec<Ground>,
        loads: Vec<Applied>,
        hung: Hung,
    ) -> Self {
        Self {
            origin,
            axis,
            ends,
            grounds,
            loads,
            hung,
        }
    }

    pub fn position(&self, point: Point) -> Real {
        along(point, self.origin, self.axis)
    }

    pub fn ends(&self) -> [Real; 2] {
        self.ends
    }

    /// Positions of its loads at a point, where the forces jump.
    pub fn jumps(&self) -> impl Iterator<Item = Real> + '_ {
        self.loads.iter().map(|l| l.at)
    }

    fn length(&self) -> Real {
        self.ends[1] - self.ends[0]
    }

    /// Forces on the section at `at` with the columns whose center is before `limit`.
    fn forces(&self, at: Real, limit: Real) -> EResult<Forces> {
        let [x, y] = self.axis;
        let line = Line {
            point: [self.origin[0] + at * x, self.origin[1] + at * y],
            // The part before the section is to the left.
            direction: [-y, x],
        };
        let unit = Plane {
            a: 1.0,
            b: 0.0,
            c: 0.0,
        };
        let (mut shear, mut moment) = (0.0, 0.0);
        for ground in &self.grounds {
            let up = ground.plan.cut(ground.plane, line)?;
            let area = ground.plan.cut(unit, line)?;
            shear += up.force - ground.weight * area.force;
            moment += up.moment - ground.weight * area.moment;
        }
        for load in self.loads.iter().filter(|l| l.at < limit) {
            shear -= load.force;
            moment += load.moment - load.force * (at - load.at);
        }
        let Hung { from, to, weight } = self.hung;
        let before = at.min(to) - from;
        if before > 0.0 {
            shear -= weight * before;
            moment -= weight * before * (at - from - before / 2.0);
        }
        Ok(Forces {
            shear: finite(shear, "shear (N)")?,
            moment: finite(moment, "bending moment (N·m)")?,
        })
    }

    pub fn section(&self, at: Real) -> EResult<Section> {
        finite(at, "position of the section (m)")?;
        let slack = SAME * self.length();
        if at < self.ends[0] - slack || at > self.ends[1] + slack {
            return Err(invalid(format!(
                "Footing: the section must be between {} m and {} m.",
                self.ends[0], self.ends[1]
            )));
        }
        Ok(Section {
            before: self.forces(at, at - slack)?,
            after: self.forces(at, at + slack)?,
        })
    }

    pub fn bending(&self) -> EResult<Bending> {
        let (mut bottom, mut top): (Option<Peak>, Option<Peak>) = (None, None);
        let least = SAME * self.size();
        let gaps = self.gaps();
        for [from, to] in gaps.iter().flat_map(|gap| self.pieces(gap.from, gap.to)) {
            let limit = middle(from, to);
            let mut sections = self.monotone(from, to, limit)?;
            for i in 1..sections.len() {
                let root = self.zero(sections[i - 1], sections[i], limit, |f| f.shear)?;
                sections.extend(root);
            }
            for at in sections {
                let value = self.forces(at, limit)?.moment;
                if value > bottom.map_or(least, |p| p.value) {
                    bottom = Some(Peak { at, value });
                }
                if value < top.map_or(-least, |p| p.value) {
                    top = Some(Peak { at, value });
                }
            }
        }
        Ok(Bending { bottom, top })
    }

    pub fn shear(&self, distance: Real) -> EResult<Option<Peak>> {
        if finite(distance, "distance to the columns (m)")? < 0.0 {
            return Err(invalid("Footing: the distance to the columns is negative."));
        }
        let mut most: Option<Peak> = None;
        for gap in self.gaps() {
            let [first, last] = gap.faces;
            let mut from = gap.from + if first { distance } else { 0.0 };
            let mut to = gap.to - if last { distance } else { 0.0 };
            if from > to {
                if !(first && last) {
                    continue;
                }
                (from, to) = (to.max(gap.from), from.min(gap.to));
            }
            for [from, to] in self.pieces(from, to) {
                let limit = middle(from, to);
                for at in self.monotone(from, to, limit)? {
                    let value = self.forces(at, limit)?.shear;
                    if most.is_none_or(|p| value.abs() > p.value.abs()) {
                        most = Some(Peak { at, value });
                    }
                }
            }
        }
        Ok(most)
    }

    /// Positions between the loads, inside the columns too, where the shear or the moment
    /// crosses zero. What only rounding takes across does not count.
    pub fn zeros(&self) -> EResult<Vec<Real>> {
        let moment = SAME * self.size();
        let shear = moment / self.length();
        let mut found = Vec::new();
        for [from, to] in self.pieces(self.ends[0], self.ends[1]) {
            let limit = middle(from, to);
            let mut sections = self.monotone(from, to, limit)?;
            // Between the zeros of the shear the moment only rises or only falls.
            for (bends, least) in [(false, shear), (true, moment)] {
                let part = |f: Forces| if bends { f.moment } else { f.shear };
                let mut roots = Vec::new();
                for ends in sections.windows(2) {
                    let [a, b] = [ends[0], ends[1]];
                    let least_end = part(self.forces(a, limit)?)
                        .abs()
                        .min(part(self.forces(b, limit)?).abs());
                    if least_end > least {
                        roots.extend(self.zero(a, b, limit, part)?);
                    }
                }
                sections.extend(&roots);
                sections.sort_by(Real::total_cmp);
                found.append(&mut roots);
            }
        }
        Ok(found)
    }

    /// A stretch cut at the loads inside it. Between columns, only other beams are.
    fn pieces(&self, from: Real, to: Real) -> Vec<[Real; 2]> {
        let mut cuts: Vec<Real> = self.jumps().filter(|at| from < *at && *at < to).collect();
        cuts.push(to);
        cuts.sort_by(Real::total_cmp);
        cuts.dedup();
        let mut start = from;
        let piece = |end| [std::mem::replace(&mut start, end), end];
        cuts.into_iter().map(piece).collect()
    }

    /// Size of the moments, to tell them from rounding.
    fn size(&self) -> Real {
        let columns = self.loads.iter();
        let columns = columns.map(|l| l.force.abs() * self.length() + l.moment.abs());
        let grounds = self.grounds.iter();
        let grounds = grounds.map(|g| g.weight.abs() * g.plan.area() * self.length());
        let hung = self.hung.weight * (self.hung.to - self.hung.from) * self.length();
        columns.chain(grounds).sum::<Real>() + hung
    }

    fn gaps(&self) -> Vec<Gap> {
        let columns = self.loads.iter().filter_map(|l| Some((l.at, l.half?)));
        let mut spans: Vec<[Real; 2]> = columns.map(|(at, half)| [at - half, at + half]).collect();
        spans.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let mut gaps = Vec::with_capacity(spans.len() + 1);
        let slack = SAME * self.length();
        let (mut from, mut after_column) = (self.ends[0], false);
        for [start, end] in spans {
            if start > from + slack {
                gaps.push(Gap {
                    from,
                    to: start,
                    faces: [after_column, true],
                });
            }
            from = from.max(end);
            after_column = true;
        }
        if self.ends[1] > from + slack {
            gaps.push(Gap {
                from,
                to: self.ends[1],
                faces: [after_column, false],
            });
        }
        gaps
    }

    /// Positions from `from` to `to`, in order, between which the shear only rises or only
    /// falls. Between vertices of the plans and points where the edge of the contact crosses
    /// their sides, the load per length is a polynomial of degree 2 and the shear one of
    /// degree 3, which four values determine.
    fn monotone(&self, from: Real, to: Real, limit: Real) -> EResult<Vec<Real>> {
        let mut breaks = vec![from, to];
        for ground in &self.grounds {
            let vertices = ground.plan.vertices();
            let q = ground.plane;
            for (i, &p) in vertices.iter().enumerate() {
                let next = vertices[(i + 1) % vertices.len()];
                let (s0, s1) = (self.position(p), self.position(next));
                breaks.push(s0);
                let q0 = geometry::linear([q.a, q.b, q.c], p);
                let q1 = geometry::linear([q.a, q.b, q.c], next);
                if (q0 < 0.0) != (q1 < 0.0) {
                    breaks.push(s0 + q0 / (q0 - q1) * (s1 - s0));
                }
            }
        }
        breaks.retain(|s| (from..=to).contains(s));
        breaks.sort_by(Real::total_cmp);
        breaks.dedup();
        let mut sections = vec![breaks[0]];
        for ends in breaks.windows(2) {
            let third = (ends[1] - ends[0]) / 3.0;
            let mut v = [0.0; 4];
            for (i, v) in v.iter_mut().enumerate() {
                *v = self.forces(ends[0] + third * i as Real, limit)?.shear;
            }
            // Differences of the values, and slope of the cubic in units of a third.
            let d1 = v[1] - v[0];
            let d2 = v[2] - 2.0 * v[1] + v[0];
            let d3 = v[3] - 3.0 * v[2] + 3.0 * v[1] - v[0];
            let mut turns = roots(d3 / 2.0, d2 - d3, d1 - d2 / 2.0 + d3 / 3.0);
            turns.sort_by(Real::total_cmp);
            let turns = turns.iter().map(|t| ends[0] + third * t);
            sections.extend(turns.filter(|s| *s > ends[0] && *s < ends[1]));
            sections.push(ends[1]);
        }
        Ok(sections)
    }

    /// Where a part of the forces crosses zero between two sections, by bisection.
    fn zero(
        &self,
        mut a: Real,
        mut b: Real,
        limit: Real,
        part: impl Fn(Forces) -> Real,
    ) -> EResult<Option<Real>> {
        let first = part(self.forces(a, limit)?);
        if first * part(self.forces(b, limit)?).signum() >= 0.0 {
            return Ok(None);
        }
        while b - a > 1e-15 * self.length() {
            let at = middle(a, b);
            if at <= a || at >= b {
                break;
            }
            if part(self.forces(at, limit)?) * first.signum() > 0.0 {
                a = at;
            } else {
                b = at;
            }
        }
        Ok(Some(middle(a, b)))
    }
}

fn middle(a: Real, b: Real) -> Real {
    a + (b - a) / 2.0
}

/// Real roots of `a·t² + b·t + c`, without losing digits when `a` is small. Those that do not
/// exist come out as infinite or NaN, which the caller's range leaves out.
fn roots(a: Real, b: Real, c: Real) -> [Real; 2] {
    let square = b * b - 4.0 * a * c;
    if square < 0.0 {
        return [Real::NAN; 2];
    }
    let q = -(b + math::sqrt(square) * b.signum()) / 2.0;
    [q / a, c / q]
}
