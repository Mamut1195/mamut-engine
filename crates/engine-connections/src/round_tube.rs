//! Joints of round tubes: the chord as a ring that yields, the line around a branch, and the
//! form of the fits to tests.
//!
//! A branch loads its chord mostly at its two sides, the saddles, where the chord is stiff. A
//! slice of the chord then bends as a ring with four hinges (Togo). Its strength is exact here,
//! for any branches at the same place of the chord. How long the slice is comes from tests, so
//! the caller gives it.
use crate::search::solve;
use crate::{finite, invalid, not_negative, positive};
use engine_core::math;
use engine_core::{EResult, Real};
use std::f64::consts::PI;

/// Places of the ring where a hinge can form, besides those of the loads. The true one can be
/// between two of them, and then the strength is about a hundred-thousandth too high.
const PLACES: usize = 1440;
/// Changes of hinge at most. Each one leaves a state that the ring can take.
const CHANGES: usize = 200;
/// Points of the line around a branch. Its error falls faster than any power of them.
const POINTS: usize = 256;

/// Force on a ring.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RingLoad {
    /// From the top, clockwise, rad.
    pub angle: Real,
    /// To the right and up, N.
    pub force: [Real; 2],
}

/// Slice of a round tube that forces in its plane bend.
#[derive(Clone, Debug, PartialEq)]
pub struct Ring {
    /// Of the middle of the wall, m.
    pub radius: Real,
    /// At any places. The rest of the tube balances what they leave with the shear of its wall.
    pub loads: Vec<RingLoad>,
}

impl Ring {
    /// Least moment that the ring needs to resist at every section, N·m, to take its loads: it
    /// yields when its plastic moment is this one.
    ///
    /// Any moments `a + b cos φ + c sin φ` keep the balance of a closed ring. The least largest
    /// one is that of a mechanism with four hinges that turn to alternate sides, and the search
    /// changes one hinge at a time. The axial force in the wall is left out.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn least_moment(&self) -> EResult<Real> {
        positive(self.radius, "radius of the ring (m)")?;
        for load in &self.loads {
            finite(load.angle, "place of a load on the ring (rad)")?;
            finite(load.force[0], "load on the ring (N)")?;
            finite(load.force[1], "load on the ring (N)")?;
        }
        let turn = 2.0 * PI;
        let own = self
            .loads
            .iter()
            .map(|l| l.angle - turn * (l.angle / turn).floor());
        let mut places: Vec<Real> = (0..PLACES)
            .map(|i| turn * i as Real / PLACES as Real)
            .chain(own)
            .collect();
        places.sort_by(Real::total_cmp);
        places.dedup();
        let points: Vec<_> = places
            .iter()
            .map(|place| {
                let (sin, cos) = math::sin_cos(*place);
                ([1.0, cos, sin], self.moment(*place))
            })
            .collect();
        let size: Real = self
            .loads
            .iter()
            .map(|l| self.radius * math::hypot(l.force[0], l.force[1]))
            .sum();
        let mut hinges = [0, 1, 2, 3].map(|i| i * places.len() / 4);
        let mut least = Real::INFINITY;
        for _ in 0..CHANGES {
            let at = hinges.map(|i| points[i]);
            // How much each hinge turns, for the ring to close.
            let turns = [0, 1, 2, 3].map(|k| {
                let [a, b, c] = [1, 2, 3].map(|j| at[(k + j) % 4].0);
                let sign = if k % 2 == 0 { 1.0 } else { -1.0 };
                sign * (a[1] * b[2] - a[2] * b[1] + b[1] * c[2] - b[2] * c[1] + c[1] * a[2]
                    - c[2] * a[1])
            });
            let work: Real = turns.iter().zip(at).map(|(turn, (_, m))| turn * m).sum();
            let level = work / turns.iter().map(|t| t.abs()).sum::<Real>();
            let side = |k: usize| if turns[k] < 0.0 { -level } else { level };
            let Some(rest) = solve(
                [at[0].0, at[1].0, at[2].0],
                [0, 1, 2].map(|k| side(k) - at[k].1),
            ) else {
                break;
            };
            let total = |i: usize| {
                let (base, moment) = &points[i];
                moment + rest[0] * base[0] + rest[1] * base[1] + rest[2] * base[2]
            };
            let (mut worst, mut most) = (0, 0.0);
            for i in 0..points.len() {
                let value = total(i).abs();
                if value > most {
                    (worst, most) = (i, value);
                }
            }
            least = least.min(most);
            if most <= level.abs() * (1.0 + 1e-10) + 1e-14 * size {
                break;
            }
            // The new hinge takes the place of the neighbor that turns to its same side.
            let after = hinges.iter().position(|h| *h > worst).unwrap_or(0);
            let before = (after + 3) % 4;
            let same = |k: usize| (side(k) >= 0.0) == (total(worst) >= 0.0);
            hinges[if same(before) { before } else { after }] = worst;
            hinges.sort_unstable();
        }
        // Less than what rounding leaves is nothing.
        Ok(if least <= 1e-12 * size { 0.0 } else { least })
    }

    /// Moment at a place of the ring open at the top, from the loads before it and from the shear
    /// of the tube that balances all of them, N·m.
    fn moment(&self, place: Real) -> Real {
        let r = self.radius;
        let (sin, cos) = math::sin_cos(place);
        let (mut moment, mut torque, mut force) = (0.0, 0.0, [0.0; 2]);
        let turn = 2.0 * PI;
        for load in &self.loads {
            let (s, c) = math::sin_cos(load.angle);
            let [x, y] = load.force;
            // Clockwise.
            torque += r * (c * x - s * y);
            force = [force[0] + x, force[1] + y];
            if load.angle - turn * (load.angle / turn).floor() < place {
                moment += r * ((c - cos) * x - (s - sin) * y);
            }
        }
        // Shear flow of a thin tube: `V sin/πr` for a force, and `T/2πr²` for a torque.
        moment
            + r / PI
                * (force[1] * (1.0 - cos - place * sin / 2.0)
                    - force[0] * (sin - place * cos) / 2.0)
            - torque / turn * (place - sin)
    }
}

/// Branch that reaches a round chord.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoundBranch {
    /// Of the branch, m.
    pub diameter: Real,
    /// From the chord to the branch, rad.
    pub angle: Real,
    /// Around the chord, clockwise from its top, rad.
    pub around: Real,
}

impl RoundBranch {
    /// Checks the sizes against the diameter of the chord, m, which the branch does not pass.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn check(&self, chord: Real) -> EResult<()> {
        positive(chord, "diameter of the chord (m)")?;
        finite(self.around, "place of the branch around the chord (rad)")?;
        if positive(self.diameter, "diameter of the branch (m)")? > chord {
            return Err(invalid("A branch cannot be wider than its chord."));
        }
        if positive(self.angle, "angle of the branch (rad)")? >= PI {
            return Err(invalid(
                "The angle of a branch goes from 0 to π rad, from the chord.",
            ));
        }
        Ok(())
    }

    /// Loads of the branch on a ring of the chord, `[diameter, thickness]`, m: half of the force
    /// normal to the chord at each saddle, N, positive outward, and the couple of a moment about
    /// the axis of the chord, N·m, positive when it pulls the saddle at the larger angle.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range or a branch as wide as its chord,
    /// whose forces pass by the walls without bending them.
    pub fn saddles(&self, chord: [Real; 2], normal: Real, moment: Real) -> EResult<[RingLoad; 2]> {
        self.check(chord[0])?;
        let radius = mean_radius(chord)?;
        let width = self.diameter / chord[0];
        if width >= 1.0 {
            return Err(invalid(
                "A branch as wide as its chord does not bend a ring; use a fit of tests.",
            ));
        }
        finite(normal, "force across the chord (N)")?;
        finite(moment, "moment across the chord (N·m)")?;
        let half = math::atan2(width, math::sqrt(1.0 - width * width));
        let (sin, cos) = math::sin_cos(self.around);
        let couple = moment / (2.0 * radius * width);
        Ok([-1.0, 1.0].map(|side| {
            let force = normal / 2.0 + side * couple;
            RingLoad {
                angle: self.around + side * half,
                force: [force * sin, force * cos],
            }
        }))
    }

    /// Largest force per length, N/m, on the line around the branch, of a force normal to the
    /// chord, N, and of moments along and across it, N·m, by the elastic theory. The line is the
    /// ellipse in which the branch cuts a plane; on the chord it is longer.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn peak(&self, normal: Real, [along, across]: [Real; 2]) -> EResult<Real> {
        self.check(self.diameter)?;
        finite(normal, "force across the chord (N)")?;
        finite(along, "moment along the chord (N·m)")?;
        finite(across, "moment across the chord (N·m)")?;
        let b = self.diameter / 2.0;
        let a = b / math::sin(self.angle);
        let (mut length, mut inertias) = (0.0, [0.0; 2]);
        for i in 0..POINTS {
            let (sin, cos) = math::sin_cos(2.0 * PI * i as Real / POINTS as Real);
            let step = math::hypot(a * sin, b * cos) * 2.0 * PI / POINTS as Real;
            length += step;
            inertias[0] += a * cos * a * cos * step;
            inertias[1] += b * sin * b * sin * step;
        }
        // The worst point of an ellipse under both moments.
        let bent = math::hypot(along * a / inertias[0], across * b / inertias[1]);
        Ok(normal.abs() / length + bent)
    }
}

/// Radius of the middle of the wall of a tube `[diameter, thickness]`, m.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for sizes out of range.
pub fn mean_radius([diameter, thickness]: [Real; 2]) -> EResult<Real> {
    let radius = (positive(diameter, "diameter of the chord (m)")?
        - positive(thickness, "thickness of the chord (m)")?)
        / 2.0;
    if radius <= thickness / 2.0 {
        return Err(invalid("The thickness of a tube is less than its radius."));
    }
    Ok(radius)
}

/// Fit of tests of what a round chord resists across it, over `f t²`:
/// `c (1 + a β^p)/(1 − b β) γ^q g`, with β the diameter of the branch over that of the chord, γ
/// half the diameter of the chord over its thickness, and g the effect of the gap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoundFit {
    /// Coefficient c, with any factor.
    pub coefficient: Real,
    /// Coefficient a and exponent p of the width.
    pub width: [Real; 2],
    /// Coefficient b of the width below.
    pub width_below: Real,
    /// Exponent q of the slenderness.
    pub slenderness_exponent: Real,
    /// Effect of the gap to another branch.
    pub gap: Option<GapFit>,
}

/// Effect of a gap g on a [`RoundFit`]: `1 + A γ^p/(B + C (g/t)^e + D exp(r g/t))`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GapFit {
    /// Gap between the branches along the chord, m; negative where they overlap.
    pub gap: Real,
    /// A and p.
    pub slenderness: [Real; 2],
    /// B.
    pub constant: Real,
    /// C and e.
    pub power: [Real; 2],
    /// D and r.
    pub exponential: [Real; 2],
}

impl GapFit {
    fn factor(&self, [diameter, thickness]: [Real; 2]) -> EResult<Real> {
        let g = finite(self.gap, "gap (m)")? / thickness;
        let mut below = finite(self.constant, "effect of the gap")?;
        for value in self
            .slenderness
            .iter()
            .chain(&self.power)
            .chain(&self.exponential)
        {
            finite(*value, "effect of the gap")?;
        }
        if self.power[0] != 0.0 {
            if g < 0.0 {
                return Err(invalid(
                    "A power of the gap has no value where the branches overlap; use the overlap of their walls.",
                ));
            }
            below += self.power[0] * math::powf(g, self.power[1]);
        }
        below += self.exponential[0] * math::exp(self.exponential[1] * g);
        let gamma = diameter / (2.0 * thickness);
        let above = self.slenderness[0] * math::powf(gamma, self.slenderness[1]);
        positive(
            1.0 + above / positive(below, "divisor of the effect of the gap")?,
            "effect of the gap",
        )
    }
}

impl RoundFit {
    /// Its value for a branch of some `diameter` on a chord `[diameter, thickness]`, m.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values out of range.
    pub fn value(&self, branch: Real, chord: [Real; 2]) -> EResult<Real> {
        mean_radius(chord)?;
        let beta = positive(branch, "diameter of the branch (m)")? / chord[0];
        for value in self.width.iter().chain([&self.width_below]) {
            finite(*value, "effect of the width")?;
        }
        finite(self.slenderness_exponent, "exponent of the slenderness")?;
        let above = 1.0 + self.width[0] * math::powf(beta, self.width[1]);
        let below = 1.0 - self.width_below * beta;
        let gamma = chord[0] / (2.0 * chord[1]);
        let gap = self.gap.map_or(Ok(1.0), |g| g.factor(chord))?;
        Ok(positive(self.coefficient, "coefficient of the fit")?
            * positive(above, "effect of the width")?
            / positive(below, "effect of the width")?
            * math::powf(gamma, self.slenderness_exponent)
            * gap)
    }
}

/// Use of several effects, each one with its own exponent, from the share that each uses alone:
/// the u that makes `Σ (shareᵢ/u)^eᵢ = 1`, so that it grows in proportion to the load.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for a negative share or an exponent below 1.
pub fn interaction<const N: usize>(shares: [Real; N], exponents: [Real; N]) -> EResult<Real> {
    let (mut low, mut high): (Real, Real) = (0.0, 0.0);
    for (share, exponent) in shares.iter().zip(exponents) {
        not_negative(*share, "share of a strength")?;
        if finite(exponent, "exponent of the interaction")? < 1.0 {
            return Err(invalid("The exponents of the interaction are at least 1."));
        }
        (low, high) = (low.max(*share), high + share);
    }
    // It is between the largest share and the sum of all.
    while high - low > 1e-15 * high {
        let middle = (low + high) / 2.0;
        if middle <= low || middle >= high {
            break;
        }
        let sum: Real = shares
            .iter()
            .zip(exponents)
            .map(|(s, e)| math::powf(s / middle, e))
            .sum();
        if sum > 1.0 {
            low = middle;
        } else {
            high = middle;
        }
    }
    Ok(high)
}
