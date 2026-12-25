//! Two rectangular footings joined by a strap beam.
use super::combined::{check_column, sides, Applied, Beam, Ground};
use super::{
    finite, invalid, Bending, Column, Contact, Load, NoEquilibrium, Peak, Plan, Point, Pressure,
    Section,
};
use engine_core::math;
use engine_core::{EResult, Real};

/// One of the footings that a strap joins.
#[derive(Clone, Debug, PartialEq)]
pub struct StrapFooting {
    /// Its plan, made by [`Plan::rectangle`]; it need not be parallel to the strap.
    pub plan: Plan,
    /// Its column, inside the plan.
    pub column: Column,
    /// Uniform load on it, Pa: its weight and what is on it, less the pressure of the water.
    pub weight: Real,
}

/// Why the strap does not work.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StrapFailure {
    /// Index of the footing that fails, in the order given.
    pub footing: usize,
    /// Force that the ground would have to give it, N, positive upward.
    pub force: Real,
    /// [`NoEquilibrium::NotCompressed`] when the footing lifts, as the strap pulls it up more
    /// than its column and weight push it down; [`NoEquilibrium::ResultantOutside`] when it
    /// overturns across the strap.
    pub reason: NoEquilibrium,
}

/// Two rectangular footings joined by a rigid, weightless strap beam with no ground under it:
/// usually one at a boundary, with its column off center, and an interior one.
///
/// # Statics
/// The strap goes from the center of the first footing to that of the second. Along it, the
/// resultant of the ground under each footing is at the center of the footing, so the strap
/// takes all the moment of the columns that are off center, and their moments in that
/// direction. With `L` between centers, columns at `s₁` and `s₂` from the first center, and
/// their moments `m` that press toward the second footing:
/// `R₂ = (n₁s₁ + m₁ + n₂s₂ + m₂)/L` and `R₁ = n₁ + n₂ − R₂`.
///
/// Across the strap, each footing takes the moment of its own column, with linear pressure and
/// uplift if needed ([`Plan::contact`]); the strap has no torsion. A column at a corner of a
/// site needs a second strap, which is not covered.
///
/// This is equilibrium only. That both footings settle alike, as the centered resultants
/// suppose, needs a stiff strap and similar pressures; the caller compares them.
///
/// # Sections and signs
/// As in [`Combined`](super::Combined): positive shear pushes the part before the section up,
/// and a positive moment stretches the bottom. Positions are from the center of the first
/// footing toward the second. Between the footings the forces are those of the strap alone.
/// Over a footing they are those of strap and footing together, supposing that the footing
/// pushes the strap up where the ground pushes the footing.
///
/// ```
/// use engine_geo::footing::*;
/// // 800 kN at 0.6 m from the center of its footing, away from the other, 5.2 m apart.
/// let footing = |b, l, x, n, at| -> Result<_, engine_core::EngineError> {
///     let load = Load { n, mx: 0.0, my: 0.0, about: [at, 0.0] };
///     let plan = Plan::rectangle(b, l, [x, 0.0], 0.0)?;
///     Ok(StrapFooting { plan, column: Column { load, half: [0.2, 0.2] }, weight: 0.0 })
/// };
/// let pair = [footing(1.6, 2.4, 0.8, 800e3, 0.2)?, footing(2.5, 2.5, 6.0, 1200e3, 6.0)?];
/// let Ok(strap) = Strap::new(&pair)? else { panic!() };
/// assert!((strap.reactions()[0] - 800e3 * 5.8 / 5.2).abs() < 1e-6);
/// # Ok::<(), engine_core::EngineError>(())
/// ```
#[derive(Clone, Debug)]
pub struct Strap {
    reactions: [Real; 2],
    pressures: [Pressure; 2],
    clear: [Real; 2],
    columns: [Applied; 2],
    beam: Beam,
}

impl Strap {
    /// Solves the statics, or says which footing fails.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for plans not made by
    /// [`Plan::rectangle`], a column that is not inside its footing or has a negative size, or
    /// footings that leave no clear strap between them, measured along it; and those of
    /// [`Plan::contact`].
    pub fn new(footings: &[StrapFooting; 2]) -> EResult<Result<Self, StrapFailure>> {
        for footing in footings {
            check_column(&footing.column, &sides(&footing.plan)?)?;
            finite(footing.weight, "weight less water (Pa)")?;
        }
        let centers = [footings[0].plan.centroid(), footings[1].plan.centroid()];
        let origin = centers[0];
        let (dx, dy) = (centers[1][0] - origin[0], centers[1][1] - origin[1]);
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
        let axis = [dx / length, dy / length];
        let across = [-axis[1], axis[0]];
        let extent = |plan: &Plan| {
            let along = plan.vertices().iter();
            let along = along.map(|v| (v[0] - origin[0]) * axis[0] + (v[1] - origin[1]) * axis[1]);
            along.fold([Real::INFINITY, Real::NEG_INFINITY], |[a, b], s| {
                [a.min(s), b.max(s)]
            })
        };
        let [first, second] = [extent(&footings[0].plan), extent(&footings[1].plan)];
        let clear = [first[1], second[0]];
        if clear[0] >= clear[1] {
            return Err(no_strap());
        }

        let mut loads = Vec::with_capacity(2);
        for footing in footings {
            let half = half_along(footing, axis)?;
            loads.push(Applied::new(&footing.column.load, origin, axis, half));
        }
        let moment: Real = loads.iter().map(|l| l.force * l.at + l.moment).sum();
        let second_reaction = moment / length;
        let reactions = [
            loads[0].force + loads[1].force - second_reaction,
            second_reaction,
        ];

        let mut pressures = Vec::with_capacity(2);
        // The interior footing first: it is the one that usually lifts.
        for i in [1, 0] {
            let StrapFooting {
                plan,
                column,
                weight,
            } = &footings[i];
            let own = Applied::new(&column.load, centers[i], across, 0.0);
            let turn = own.force * own.at + own.moment;
            let force = reactions[i] + weight * plan.area();
            let load = Load {
                n: force,
                mx: -turn * across[1],
                my: turn * across[0],
                about: centers[i],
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
        let pressures = [pressures[1], pressures[0]];
        let grounds = footings.iter().zip(&pressures);
        let grounds = grounds.map(|(f, p)| Ground::new(&f.plan, p.plane, f.weight));
        let ends = [first[0].min(second[0]), first[1].max(second[1])];
        Ok(Ok(Self {
            reactions,
            pressures,
            clear,
            columns: [loads[0], loads[1]],
            beam: Beam::new(origin, axis, ends, grounds.collect(), loads),
        }))
    }

    /// Upward force that each footing gives to the strap and its column, N: that of the ground
    /// less the uniform load on the footing. A negative one hangs part of the footing's weight
    /// from the strap.
    pub fn reactions(&self) -> [Real; 2] {
        self.reactions
    }

    /// Pressure of the ground under each footing, its uniform load included.
    pub fn pressures(&self) -> &[Pressure; 2] {
        &self.pressures
    }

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
        let [first, second] = &self.columns;
        [first, second].map(|c| [c.at - c.half, c.at + c.half])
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

    /// Largest moments outside the columns: at their faces or where the shear is zero.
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
