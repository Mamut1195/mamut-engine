//! Ultimate lateral load of a pile by Broms (1964): clay or sand, free or fixed head.
//!
//! A hand method, to check [`bending`](super::bending): the ground is uniform and everywhere at
//! its limit, `9·su·b` in clay below the first `1.5·b`, and `3·Kp·γ'·z·b` in sand. It gives the
//! load that breaks the pile or the ground, not the movement, and it takes no axial load. Do not
//! use it for layers, or for clay that gets weaker with cyclic loading.
//!
//! The pile fails in the first of these ways that its length allows:
//! - short: the ground gives way along the whole pile;
//! - intermediate, only with a fixed head: a plastic hinge at the head, and the pile turns;
//! - long: a plastic hinge in the ground, and one at the head if it is fixed.
//!
//! Formulas from the statics of Broms' pressures as described in Reese (1986), *Behavior of Piles
//! and Pile Groups Under Lateral Load*, FHWA/RD-85/106, 7.1. There the
//! eccentricity of a fixed head is left out in some equations; here it counts in all of them.
use super::check::{finite, invalid, non_negative, positive};
use engine_core::math;
use engine_core::{EResult, Real};

/// Pile and where its load acts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Case {
    /// Width across the load, m.
    pub width: Real,
    /// Length in the ground, m.
    pub length: Real,
    /// Height of the load above the ground, m; that of the cap with a fixed head.
    pub eccentricity: Real,
    /// Plastic moment of the section, N·m.
    pub yield_moment: Real,
    /// What the head can do.
    pub head: Head,
}

/// Head of the pile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Head {
    /// It turns freely.
    Free,
    /// The cap keeps it from turning, but lets it move sideways.
    Fixed,
}

/// Way in which the pile fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The ground, along the whole pile.
    Short,
    /// The ground and a hinge at the fixed head.
    Intermediate,
    /// Hinges in the pile.
    Long,
}

/// Ultimate load.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Broms {
    /// Load, N.
    pub load: Real,
    /// How it fails.
    pub failure: Failure,
    /// Largest moment in the ground, N·m; for a short pile with a fixed head there is none.
    pub moment: Real,
    /// Its depth, m.
    pub depth: Real,
    /// Moment at a fixed head, N·m.
    pub head_moment: Real,
}

impl Case {
    fn check(&self) -> EResult<()> {
        positive(self.width, "pile width (m)")?;
        positive(self.length, "pile length (m)")?;
        non_negative(self.eccentricity, "height of the load (m)")?;
        positive(self.yield_moment, "plastic moment (N·m)").map(|_| ())
    }

    /// Clay with a uniform undrained strength, Pa.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite. `ENG-E-0010` for values that are not positive,
    /// a negative eccentricity, or a pile no longer than 1.5 widths.
    pub fn clay(&self, strength: Real) -> EResult<Broms> {
        self.check()?;
        let q = 9.0 * positive(strength, "undrained strength (Pa)")? * self.width;
        let dead = 1.5 * self.width;
        let useful = self.length - dead;
        if useful <= 0.0 {
            return Err(invalid(
                "in clay the first 1.5 widths do not count, so the pile must be longer than that.",
            ));
        }
        // Lever of the load over the depth where the resistance starts.
        let lever = self.eccentricity + dead;
        // Depth `f` with the moment q·f·(lever + f/2) equal to `moment`.
        let hinge = |moment: Real| math::sqrt(lever * lever + 2.0 * moment / q) - lever;
        // Depth `f` where q·f·(lever + f/2) − head equals the q·(useful − f)²/4 of the rest.
        let turning = |head: Real| {
            let half = 2.0 * lever + useful;
            math::sqrt(half * half + useful * useful + 4.0 * head / q) - half
        };
        let moment = |f: Real| q * f * (lever + 0.5 * f);
        self.choose(
            Broms {
                load: q * useful,
                failure: Failure::Short,
                moment: 0.0,
                depth: 0.0,
                head_moment: q * useful * (lever + 0.5 * useful),
            },
            |head| {
                let f = turning(head);
                [q * f, moment(f) - head, dead + f]
            },
            |total| {
                let f = hinge(total);
                [q * f, dead + f]
            },
        )
    }

    /// Sand with a uniform effective unit weight, N/m³, and the passive coefficient Kp.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for values that are not positive
    /// or a negative eccentricity.
    pub fn sand(&self, unit_weight: Real, kp: Real) -> EResult<Broms> {
        self.check()?;
        // Resistance per length and depth.
        let q = 3.0
            * positive(kp, "Kp")?
            * positive(unit_weight, "effective unit weight (N/m³)")?
            * self.width;
        let (length, e) = (self.length, self.eccentricity);
        let moment = |f: Real| 0.5 * q * f * f * (e + 2.0 * f / 3.0);
        let slide = 0.5 * q * length * length;
        self.choose(
            Broms {
                load: slide,
                failure: Failure::Short,
                moment: 0.0,
                depth: 0.0,
                head_moment: slide * (e + 2.0 * length / 3.0),
            },
            |head| {
                // Moments about the toe, where the ground behind the pile pushes back.
                let load = (head + q * length * length * length / 6.0) / (e + length);
                let f = math::sqrt(2.0 * load / q);
                [load, moment(f) - head, f]
            },
            |total| {
                // The moment grows with the depth: bisection down to the last digit.
                let mut high = length;
                while moment(high) < total {
                    high *= 2.0;
                }
                let mut low = 0.0;
                for _ in 0..200 {
                    let middle = 0.5 * (low + high);
                    if middle <= low || middle >= high {
                        break;
                    }
                    if moment(middle) < total {
                        low = middle;
                    } else {
                        high = middle;
                    }
                }
                [0.5 * q * high * high, high]
            },
        )
    }

    /// Picks the failure. `turning` gives load, moment, and its depth for a pile that turns with a
    /// moment at its head, and `hinged` load and depth when the moments at both hinges add up to
    /// `total`.
    fn choose(
        &self,
        sliding: Broms,
        turning: impl Fn(Real) -> [Real; 3],
        hinged: impl Fn(Real) -> [Real; 2],
    ) -> EResult<Broms> {
        let limit = self.yield_moment;
        if self.head == Head::Fixed && sliding.head_moment <= limit {
            finite(sliding.load, "ultimate lateral load (N)")?;
            return Ok(sliding);
        }
        let (head_moment, failure) = match self.head {
            Head::Free => (0.0, Failure::Short),
            Head::Fixed => (limit, Failure::Intermediate),
        };
        let [load, moment, depth] = turning(head_moment);
        let broms = if moment <= limit {
            Broms {
                load,
                failure,
                moment,
                depth,
                head_moment,
            }
        } else {
            let [load, depth] = hinged(limit + head_moment);
            Broms {
                load,
                failure: Failure::Long,
                moment: limit,
                depth,
                head_moment,
            }
        };
        finite(broms.load, "ultimate lateral load (N)")?;
        Ok(broms)
    }
}
