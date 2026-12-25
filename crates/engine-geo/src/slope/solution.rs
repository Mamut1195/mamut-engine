//! What a method returns, and the checks of its forces.
use super::body::{Body, Slice};
use engine_core::Real;

/// `mα = cos α + sin α·tan φ/F` below which the normal force on a base is not reliable, the
/// limit of Whitman and Bailey.
const SMALL_M_ALPHA: Real = 0.2;
/// Share of the largest normal force between slices below which its place means nothing.
const SMALL_SIDE_FORCE: Real = 1e-3;
/// Relative size below which a force is rounding.
const ROUNDING: Real = 1e-9;

/// Forces on the base of a slice, N/m.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BaseForce {
    /// `x` of its uphill and downhill ends, m.
    pub ends: [Real; 2],
    /// Inclination, rad, positive when the base goes down toward the toe.
    pub inclination: Real,
    /// Length, m.
    pub length: Real,
    /// Total normal force, positive in compression.
    pub normal: Real,
    /// Part of the normal force carried by the pore water.
    pub pore: Real,
    /// Shear force that holds the slice: the strength divided by the factor of safety.
    pub shear: Real,
}

/// Total forces between two slices, water included, N/m.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SideForces {
    /// Where the slices meet, m.
    pub x: Real,
    /// Horizontal force, positive in compression.
    pub normal: Real,
    /// Vertical force, positive when the uphill slice hangs on the downhill one.
    pub shear: Real,
    /// Level `y` where the horizontal force acts, m; `None` if the force is too small to have a
    /// place.
    pub thrust: Option<Real>,
}

/// Reason not to trust a factor of safety. Each `[from, to]` is a range of `x`, from the uphill
/// end down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Warning {
    /// The effective normal force on the base is negative: the ground would have to pull. Usual
    /// at the upper end of a cohesive slope; add a [`Crack`](super::Crack).
    BaseTension {
        /// Range where it happens, m.
        range: [Real; 2],
    },
    /// `mα` is below 0.2, so the normal force is unreliable and the factor may be too high or too
    /// low. It comes from a base too steep, usually at the toe; use another surface.
    SmallMAlpha {
        /// Range where it happens, m.
        range: [Real; 2],
        /// Lowest value.
        lowest: Real,
    },
    /// The slices pull from each other.
    SideTension {
        /// Range where it happens, m.
        range: [Real; 2],
    },
    /// The line of thrust leaves the mass: no distribution of pressure on the sides of the slices
    /// gives these forces. Try another [`SideForce`](super::SideForce).
    ThrustOutside {
        /// Range where it happens, m.
        range: [Real; 2],
    },
}

impl Warning {
    /// Same kind of warning, wherever it is.
    pub(super) fn is_like(&self, other: &Self) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }
}

/// Factor of safety of a slip surface by one method, with its forces.
#[derive(Clone, Debug, PartialEq)]
pub struct Solution {
    /// Factor by which the strength can be divided until the mass slides.
    pub factor: Real,
    /// Scale `λ` of the side forces, `X = λ·f·E`, in the methods that find it. With a constant
    /// `f` it is the tangent of their inclination.
    pub lambda: Option<Real>,
    /// Bases of the slices, from the upper end to the toe.
    pub bases: Vec<BaseForce>,
    /// Forces between slices, in the same order; empty in the methods that do not find them.
    pub sides: Vec<SideForces>,
    /// What makes the solution inadmissible or doubtful; empty if nothing does.
    pub warnings: Vec<Warning>,
}

impl Slice {
    /// Normal and shear forces on the base from the vertical equilibrium, with `vertical` the
    /// load plus the shear of the neighbors, and `mα`. `inverse` is 1/F.
    pub fn base_from_vertical(&self, vertical: Real, inverse: Real) -> (Real, Real, Real) {
        let m_alpha = self.m_alpha(inverse);
        let fixed = (self.cohesion - self.pore * self.friction) * inverse;
        let normal = (vertical - fixed * self.sine) / m_alpha;
        (normal, self.shear(normal, inverse), m_alpha)
    }

    pub fn m_alpha(&self, inverse: Real) -> Real {
        self.cosine + self.sine * self.friction * inverse
    }

    /// Mobilized shear force with a total normal force.
    pub fn shear(&self, normal: Real, inverse: Real) -> Real {
        (self.cohesion + (normal - self.pore) * self.friction) * inverse
    }
}

impl Body {
    /// Largest 1/F before `mα` of some slice becomes zero, infinite if none does.
    pub(super) fn largest_inverse(&self) -> Real {
        self.slices
            .iter()
            .filter(|s| s.sine * s.friction < 0.0)
            .map(|s| -s.cosine / (s.sine * s.friction))
            .fold(Real::INFINITY, Real::min)
    }

    /// Size of the forces on the slices, to scale a residual.
    pub(super) fn scale(&self) -> Real {
        let sum: Real = self
            .slices
            .iter()
            .map(|s| s.load.vertical.abs() + s.load.downhill.abs())
            .sum();
        sum.max(Real::MIN_POSITIVE)
    }

    /// Puts together a solution. `forces` are the normal and shear forces on each base.
    pub(super) fn solution(
        &self,
        inverse: Real,
        lambda: Option<Real>,
        forces: &[[Real; 2]],
        sides: Vec<SideForces>,
        uses_m_alpha: bool,
    ) -> Solution {
        let bases: Vec<BaseForce> = self
            .slices
            .iter()
            .zip(forces)
            .map(|(s, [normal, shear])| BaseForce {
                ends: s.edges.map(|e| self.uphill * e.uphill),
                inclination: engine_core::math::atan2(s.sine, s.cosine),
                length: s.length,
                normal: *normal,
                pore: s.pore,
                shear: *shear,
            })
            .collect();
        let small = ROUNDING * self.scale();
        let mut warnings = Vec::new();
        ranges(
            &bases,
            |i| bases[i].normal - bases[i].pore < -small,
            |range, _| {
                warnings.push(Warning::BaseTension { range });
            },
        );
        if uses_m_alpha {
            let m_alpha = |i: usize| self.slices[i].m_alpha(inverse);
            ranges(
                &bases,
                |i| m_alpha(i) < SMALL_M_ALPHA,
                |range, indices| {
                    let lowest = indices.map(m_alpha).fold(Real::INFINITY, Real::min);
                    warnings.push(Warning::SmallMAlpha { range, lowest });
                },
            );
        }
        let largest = sides.iter().fold(0.0, |m: Real, s| m.max(s.normal.abs()));
        let mut range_of = |test: &dyn Fn(usize) -> bool, kind: fn([Real; 2]) -> Warning| {
            let mut start = None;
            for i in 0..=sides.len() {
                match (start, i < sides.len() && test(i)) {
                    (None, true) => start = Some(i),
                    (Some(from), false) => {
                        warnings.push(kind([sides[from].x, sides[i - 1].x]));
                        start = None;
                    }
                    _ => {}
                }
            }
        };
        range_of(
            &|i| sides[i].normal < -SMALL_SIDE_FORCE * largest,
            |range| Warning::SideTension { range },
        );
        range_of(
            &|i| {
                let edge = &self.slices[i].edges[1];
                sides[i].normal > SMALL_SIDE_FORCE * largest
                    && sides[i]
                        .thrust
                        .is_some_and(|y| y < edge.base || y > edge.top)
            },
            |range| Warning::ThrustOutside { range },
        );
        Solution {
            factor: 1.0 / inverse,
            lambda,
            bases,
            sides,
            warnings,
        }
    }
}

/// Calls `found` for each run of consecutive bases that meet `test`.
fn ranges(
    bases: &[BaseForce],
    test: impl Fn(usize) -> bool,
    mut found: impl FnMut([Real; 2], std::ops::Range<usize>),
) {
    let mut i = 0;
    while i < bases.len() {
        let start = i;
        while i < bases.len() && test(i) {
            i += 1;
        }
        if i > start {
            found([bases[start].ends[0], bases[i - 1].ends[1]], start..i);
        } else {
            i += 1;
        }
    }
}
