//! Rectangular footings joined by strap beams.
use super::combined::{check_column, sides, Applied, Beam, Ground, Hung};
use super::{
    finite, invalid, Bending, Column, Contact, Load, NoEquilibrium, Peak, Plan, Point, Pressure,
    Section,
};
use engine_core::math;
use engine_core::{EResult, Real};

/// Least sine of the angle between the two straps of a footing: 30°. Closer to one line, their
/// moments can be more than twice that of the column and cancel each other, and it is the
/// stiffness of the straps and of the ground that shares it, not equilibrium.
const LEAST_SINE: Real = 0.5 - 1e-9;

/// One of the footings that the straps join.
#[derive(Clone, Debug, PartialEq)]
pub struct StrapFooting {
    /// Its plan, made by [`Plan::rectangle`]; it need not be parallel to the straps.
    pub plan: Plan,
    /// Its column, inside the plan.
    pub column: Column,
    /// Uniform load on it, Pa: its weight and what is on it, less the pressure of the water.
    pub weight: Real,
}

/// Beam from the center of one footing to that of another.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StrapLine {
    /// Indices of its footings. Positions along it go from the first to the second.
    pub footings: [usize; 2],
    /// Uniform load down on the stretch with no footing under it, N/m.
    pub weight: Real,
}

/// Why the straps do not work.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StrapFailure {
    /// Index of the footing that fails, in the order given.
    pub footing: usize,
    /// Force that the ground would have to give it, N, positive upward.
    pub force: Real,
    /// [`NoEquilibrium::NotCompressed`] when the footing lifts, as the straps pull it up more
    /// than its column and weight push it down; [`NoEquilibrium::ResultantOutside`] when it
    /// overturns across its only strap.
    pub reason: NoEquilibrium,
}

/// Rectangular footings joined by rigid strap beams with no ground under them: usually one at a
/// boundary, with its column off center, and an interior one; or one at a corner of the site,
/// with a strap along each boundary.
///
/// # Statics
/// A strap goes from the center of a footing to that of another, and has no torsion. Along it,
/// the resultant of the ground under each footing is at the center of the footing.
///
/// A footing with one strap gives it all the moment of its column along the strap. Across the
/// strap, the ground takes it, with linear pressure and uplift if needed ([`Plan::contact`]).
/// A footing with two straps, along `e₁` and `e₂`, has the resultant at its center in both
/// directions. The moment vector of its column `T`, whose components press toward x and y, is
/// that of both straps: `m₁e₁ + m₂e₂ = T`, two equations with two unknowns. So each footing is
/// solved alone, also when the straps close a ring.
///
/// A strap of length `L` with the moments `m₁` and `m₂` at its ends, and a load `W` at `s`,
/// pushes its second footing down with `(m₁ + m₂ + W·s)/L`, and the first one, with the rest of
/// `W`. The ground gives each footing what its column and its straps push down.
///
/// Three straps, or two nearly in line as those of the middle footing of a row, leave more
/// unknowns than equations. What solves them is the stiffness of the straps beside that of the
/// ground, so they are rejected.
///
/// This is equilibrium only. That the footings settle alike, as the centered resultants
/// suppose, needs stiff straps and similar pressures; the caller compares them.
///
/// ```
/// use engine_geo::footing::*;
/// // 600 kN at a corner, 0.5 m off both center lines, with straps of 5 m along x and 4 m along y.
/// let footing = |x, y, n, off| -> Result<_, engine_core::EngineError> {
///     let load = Load { n, mx: 0.0, my: 0.0, about: [x - off, y - off] };
///     let plan = Plan::rectangle(1.6, 1.6, [x, y], 0.0)?;
///     Ok(StrapFooting { plan, column: Column { load, half: [0.2, 0.2] }, weight: 0.0 })
/// };
/// let footings = [
///     footing(0.0, 0.0, 600e3, 0.5)?,
///     footing(5.0, 0.0, 800e3, 0.0)?,
///     footing(0.0, 4.0, 700e3, 0.0)?,
/// ];
/// let lines = [[0, 1], [0, 2]].map(|footings| StrapLine { footings, weight: 0.0 });
/// let Ok(straps) = Straps::new(&footings, &lines)? else { panic!() };
/// // 600 + 600·0.5/5 + 600·0.5/4, with the same pressure everywhere under the corner.
/// assert!((straps.reactions()[0] - 735e3).abs() < 1e-6);
/// assert!((straps.pressures()[0].max - 735e3 / 2.56).abs() < 1e-6);
/// assert!((straps.pressures()[0].at([0.8, 0.8]) - 735e3 / 2.56).abs() < 1e-6);
/// # Ok::<(), engine_core::EngineError>(())
/// ```
#[derive(Clone, Debug)]
pub struct Straps {
    reactions: Vec<Real>,
    pressures: Vec<Pressure>,
    straps: Vec<Strap>,
}

/// One of the beams of [`Straps`].
///
/// # Sections and signs
/// As in [`Combined`](super::Combined): positive shear pushes the part before the section up,
/// and a positive moment stretches the bottom. Positions are from the center of the first
/// footing toward the second. Between the footings the forces are those of the strap alone.
/// Over a footing they are those of strap and footing together, supposing that the footing
/// pushes the strap up where the ground pushes the footing. The other strap of a footing joins
/// at its center, where the forces jump.
#[derive(Clone, Debug)]
pub struct Strap {
    clear: [Real; 2],
    columns: [[Real; 2]; 2],
    beam: Beam,
}

/// A strap line in the plan.
struct Axis {
    origin: Point,
    along: Point,
    length: Real,
    /// First and last position of each of its footings.
    extents: [[Real; 2]; 2],
}

/// What a strap does to its two footings: the moment of their columns that it takes, positive
/// if it presses what is after it, and its push down, N.
struct Ends {
    moments: [Real; 2],
    forces: [Real; 2],
}

impl Straps {
    /// Solves the statics, or says which footing fails.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for plans not made by
    /// [`Plan::rectangle`], a column that is not inside its footing or has a negative size, a
    /// negative weight of a strap, footings that leave no clear strap between them, measured
    /// along it, or a footing without straps, with more than two, or with two that are less than
    /// 30° from one line; and those of [`Plan::contact`].
    pub fn new(
        footings: &[StrapFooting],
        lines: &[StrapLine],
    ) -> EResult<Result<Self, StrapFailure>> {
        for footing in footings {
            check_column(&footing.column, &sides(&footing.plan)?)?;
            finite(footing.weight, "weight less water (Pa)")?;
        }
        let axes = lines.iter().map(|line| Axis::new(footings, line));
        let axes = axes.collect::<EResult<Vec<_>>>()?;
        // The straps of each footing, and which of their ends it is.
        let mut joined: Vec<Vec<(usize, usize)>> = vec![Vec::new(); footings.len()];
        for (k, line) in lines.iter().enumerate() {
            for (end, footing) in line.footings.into_iter().enumerate() {
                joined[footing].push((k, end));
            }
        }
        let mut ends: Vec<Ends> = Vec::with_capacity(lines.len());
        ends.extend(lines.iter().map(|_| Ends {
            moments: [0.0; 2],
            forces: [0.0; 2],
        }));
        for (footing, own) in footings.iter().zip(&joined) {
            let center = footing.plan.centroid();
            let press = |axis: Point| {
                let column = Applied::new(&footing.column.load, center, axis, 0.0);
                column.force * column.at + column.moment
            };
            match own[..] {
                [(k, end)] => ends[k].moments[end] = press(axes[k].along),
                [(k, end), (j, other)] => {
                    let (e, f) = (axes[k].along, axes[j].along);
                    let sine = e[0] * f[1] - e[1] * f[0];
                    if sine.abs() < LEAST_SINE {
                        return Err(invalid(
                            "Strap: two straps of a footing are less than 30° from the same \
                             line, and equilibrium does not say how they share the load: it \
                             depends on the stiffness of the straps and of the ground. Model \
                             them as members over springs.",
                        ));
                    }
                    ends[k].moments[end] = press([f[1], -f[0]]) / sine;
                    ends[j].moments[other] = press([-e[1], e[0]]) / sine;
                }
                _ => {
                    return Err(invalid(
                        "Strap: equilibrium solves a footing with one strap or two. With more, \
                         how they share the load depends on the stiffness of the straps and of \
                         the ground. Model them as members over springs.",
                    ))
                }
            }
        }
        for ((line, axis), ends) in lines.iter().zip(&axes).zip(&mut ends) {
            let hung = axis.hung(line);
            let load = hung.weight * (hung.to - hung.from);
            let middle = hung.from + (hung.to - hung.from) / 2.0;
            let second = (ends.moments[0] + ends.moments[1] + load * middle) / axis.length;
            ends.forces = [load - second, second];
        }

        let mut reactions = vec![0.0; footings.len()];
        let mut beams = Vec::with_capacity(lines.len());
        for (k, (line, axis)) in lines.iter().zip(&axes).enumerate() {
            let mut loads = Vec::with_capacity(4);
            let mut columns = [[0.0; 2]; 2];
            for (i, faces) in line.footings.into_iter().zip(&mut columns) {
                let half = half_along(&footings[i], axis.along)?;
                let load = &footings[i].column.load;
                let column = Applied::new(load, axis.origin, axis.along, half);
                *faces = [column.at - half, column.at + half];
                loads.push(column);
            }
            for (i, at) in line.footings.into_iter().zip([0.0, axis.length]) {
                for &(j, end) in joined[i].iter().filter(|(j, _)| *j != k) {
                    let other = axes[j].along;
                    let cosine = axis.along[0] * other[0] + axis.along[1] * other[1];
                    loads.push(Applied {
                        at,
                        half: None,
                        force: ends[j].forces[end],
                        moment: -ends[j].moments[end] * cosine,
                    });
                }
            }
            let hung = axis.hung(line);
            let moment: Real = loads.iter().map(|l| l.force * l.at + l.moment).sum();
            let force: Real = loads.iter().map(|l| l.force).sum();
            let load = hung.weight * (hung.to - hung.from);
            let second = (moment + load * (hung.from + hung.to) / 2.0) / axis.length;
            let [first_footing, second_footing] = line.footings;
            reactions[first_footing] = force + load - second;
            reactions[second_footing] = second;
            beams.push((loads, columns, hung));
        }

        let mut pressures = Vec::with_capacity(footings.len());
        // The last footing first: in a pair it is the interior one, which usually lifts.
        for (i, footing) in footings.iter().enumerate().rev() {
            let StrapFooting {
                plan,
                column,
                weight,
            } = footing;
            let (mut across, mut turn) = ([0.0; 2], 0.0);
            if let [(k, _)] = joined[i][..] {
                let [x, y] = axes[k].along;
                across = [-y, x];
                let own = Applied::new(&column.load, plan.centroid(), across, 0.0);
                turn = own.force * own.at + own.moment;
            }
            let force = reactions[i] + weight * plan.area();
            let load = Load {
                n: force,
                mx: -turn * across[1],
                my: turn * across[0],
                about: plan.centroid(),
            };
            match plan.contact(load)? {
                Contact::Pressed(pressure) => pressures.push(pressure),
                Contact::NoEquilibrium(reason) => {
                    return Ok(Err(StrapFailure {
                        footing: i,
                        force,
                        reason,
                    }))
                }
            }
        }
        pressures.reverse();
        let ground = |i: usize| {
            let footing = &footings[i];
            Ground::new(&footing.plan, pressures[i].plane, footing.weight)
        };
        let mut straps = Vec::with_capacity(lines.len());
        for ((line, axis), (loads, columns, hung)) in lines.iter().zip(&axes).zip(beams) {
            let [first, second] = axis.extents;
            let ends = [first[0].min(second[0]), first[1].max(second[1])];
            let grounds = line.footings.map(ground).to_vec();
            straps.push(Strap {
                clear: axis.clear(),
                columns,
                beam: Beam::new(axis.origin, axis.along, ends, grounds, loads, hung),
            });
        }
        Ok(Ok(Self {
            reactions,
            pressures,
            straps,
        }))
    }

    /// Upward force that each footing gives to its column and its straps, N: that of the ground
    /// less the uniform load on the footing. A negative one hangs part of the footing's weight
    /// from the straps.
    pub fn reactions(&self) -> &[Real] {
        &self.reactions
    }

    /// Pressure of the ground under each footing, its uniform load included.
    pub fn pressures(&self) -> &[Pressure] {
        &self.pressures
    }

    /// The beams, in the order of their lines.
    pub fn straps(&self) -> &[Strap] {
        &self.straps
    }
}

impl Axis {
    fn new(footings: &[StrapFooting], line: &StrapLine) -> EResult<Self> {
        if finite(line.weight, "weight of the strap (N/m)")? < 0.0 {
            return Err(invalid("Strap: its weight is negative."));
        }
        let pair = line.footings.map(|i| footings.get(i));
        let [Some(first), Some(second)] = pair else {
            return Err(invalid("Strap: one of its footings is not there."));
        };
        let (origin, end) = (first.plan.centroid(), second.plan.centroid());
        let (dx, dy) = (end[0] - origin[0], end[1] - origin[1]);
        let length = finite(math::hypot(dx, dy), "length of the strap (m)")?;
        let no_strap = || {
            invalid(
                "Strap: the footings leave no clear strap between them; separate them, or use \
                 one combined footing.",
            )
        };
        if length == 0.0 {
            return Err(no_strap());
        }
        let along = [dx / length, dy / length];
        let extent = |plan: &Plan| {
            let all = plan.vertices().iter();
            let all = all.map(|v| (v[0] - origin[0]) * along[0] + (v[1] - origin[1]) * along[1]);
            all.fold([Real::INFINITY, Real::NEG_INFINITY], |[a, b], s| {
                [a.min(s), b.max(s)]
            })
        };
        let axis = Self {
            origin,
            along,
            length,
            extents: [extent(&first.plan), extent(&second.plan)],
        };
        let [from, to] = axis.clear();
        if from >= to {
            return Err(no_strap());
        }
        Ok(axis)
    }

    fn clear(&self) -> [Real; 2] {
        [self.extents[0][1], self.extents[1][0]]
    }

    fn hung(&self, line: &StrapLine) -> Hung {
        let [from, to] = self.clear();
        Hung {
            from,
            to,
            weight: line.weight,
        }
    }
}

impl Strap {
    /// First and last position of the strap and its footings, m; the first is negative.
    pub fn ends(&self) -> [Real; 2] {
        self.beam.ends()
    }

    /// Stretch with no footing under it, m.
    pub fn clear(&self) -> [Real; 2] {
        self.clear
    }

    /// First and last face of each column along the strap, m.
    pub fn columns(&self) -> [[Real; 2]; 2] {
        self.columns
    }

    /// Positions where the forces jump, m: the center of each column, and that of a footing with
    /// another strap.
    pub fn jumps(&self) -> Vec<Real> {
        self.beam.jumps().collect()
    }

    /// Positions where the shear or the moment crosses zero between the jumps, m, inside the
    /// columns too.
    ///
    /// # Errors
    /// `ENG-E-0008` if the loads overflow.
    pub fn zeros(&self) -> EResult<Vec<Real>> {
        self.beam.zeros()
    }

    /// Position of a point of the plan along the strap, m.
    pub fn position(&self, point: Point) -> Real {
        self.beam.position(point)
    }

    /// Forces on the section normal to the strap at a position, m.
    ///
    /// # Errors
    /// `ENG-E-0008` for a position that is not finite, and `ENG-E-0010` outside
    /// [`Strap::ends`].
    pub fn section(&self, at: Real) -> EResult<Section> {
        self.beam.section(at)
    }

    /// Largest moments outside the columns: at their faces, where the shear is zero, or where
    /// another strap joins.
    ///
    /// # Errors
    /// `ENG-E-0008` if the loads overflow.
    pub fn bending(&self) -> EResult<Bending> {
        self.beam.bending()
    }

    /// Shear of largest magnitude at `distance`, m, or more from the faces of the columns, with
    /// the rule of [`Combined::shear`](super::Combined::shear).
    ///
    /// # Errors
    /// `ENG-E-0008` for a distance that is not finite, and `ENG-E-0010` for a negative one.
    pub fn shear(&self, distance: Real) -> EResult<Option<Peak>> {
        self.beam.shear(distance)
    }
}

/// Distance from the center of the column to its face, along the strap.
fn half_along(footing: &StrapFooting, axis: Point) -> EResult<Real> {
    let mut least = Real::INFINITY;
    for (side, half) in sides(&footing.plan)?.iter().zip(footing.column.half) {
        let cosine = (side.axis[0] * axis[0] + side.axis[1] * axis[1]).abs();
        // A strap parallel to a face, but for rounding, never crosses it.
        if cosine > 1e-12 {
            least = least.min(half / cosine);
        }
    }
    Ok(least)
}
