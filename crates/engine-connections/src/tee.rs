//! Prying: the flange of a T-stub bends, its edge presses on the support, and the bolt takes
//! more than the load.
//!
//! One half of the flange is a strip fixed at the stem, with a bolt at a distance `arm` and an
//! edge at a distance `overhang` beyond the bolt. With load `T` and prying `Q`, the bolt takes
//! `T + Q`, the moment at the stem is `T arm − Q overhang`, and that at the bolt line is
//! `Q overhang`. All values are for the length of flange that goes with one bolt.
//!
//! [`Tee`] gives the plastic strength and [`ElasticTee`] the elastic prying and stiffness.
//! Codes differ in how they measure `arm` and in the length of flange: the caller gives them.
//!
//! ```
//! use engine_connections::tee::Tee;
//! use engine_connections::yield_line::plastic_moment;
//! // 100 mm of a 16 mm flange per bolt, with a 22 mm hole.
//! let m = plastic_moment(0.016, 250e6)?;
//! let tee = Tee { arm: 0.04, overhang: 0.045, stem: m * 0.1, bolt_line: m * 0.078, bolt: 120e3 };
//! let strength = tee.strength()?;
//! assert!((strength.flange - m * 0.178 / 0.04).abs() < 1e-6);
//! assert!(tee.at(strength.total)?.bolt <= 120e3 * (1.0 + 1e-12));
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use crate::{finite, invalid, not_negative, positive};
use engine_core::{EResult, Real};

/// Half of a T-stub, for one bolt, with plastic moments.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tee {
    /// From the yield line at the stem to the bolt, m.
    pub arm: Real,
    /// From the bolt to the edge that presses, m.
    pub overhang: Real,
    /// Plastic moment of the flange at the stem, N·m.
    pub stem: Real,
    /// Plastic moment at the bolt line, less the hole if the code takes it away, N·m.
    pub bolt_line: Real,
    /// Strength of the bolt, N.
    pub bolt: Real,
}

/// Way in which a T-stub fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The flange yields at the stem and at the bolt line.
    Flange,
    /// The flange yields at the stem while the bolt breaks with prying.
    FlangeAndBolt,
    /// The bolt breaks without prying.
    Bolt,
}

/// Load of each mechanism per bolt, N.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TeeStrength {
    /// [`Failure::Flange`].
    pub flange: Real,
    /// [`Failure::FlangeAndBolt`].
    pub flange_and_bolt: Real,
    /// [`Failure::Bolt`].
    pub bolt: Real,
    /// The least of the three. It is the exact plastic limit of the strip.
    pub total: Real,
    /// The one that governs.
    pub failure: Failure,
}

/// Forces in a T-stub under a load.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Prying {
    /// Force at the edge, N.
    pub prying: Real,
    /// Force in the bolt: load plus prying, N.
    pub bolt: Real,
    /// Moment of the flange at the stem, N·m.
    pub stem: Real,
    /// Moment of the flange at the bolt line, N·m.
    pub bolt_line: Real,
}

fn forces(load: Real, prying: Real, arm: Real, overhang: Real) -> Prying {
    Prying {
        prying,
        bolt: load + prying,
        stem: load * arm - prying * overhang,
        bolt_line: prying * overhang,
    }
}

impl Tee {
    /// Strength of the three mechanisms.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values that are not positive; the bolt line may have
    /// no moment.
    pub fn strength(&self) -> EResult<TeeStrength> {
        self.check()?;
        let flange = (self.stem + self.bolt_line) / self.arm;
        let both = (self.stem + self.bolt * self.overhang) / (self.arm + self.overhang);
        let (mut total, mut failure) = (self.bolt, Failure::Bolt);
        for (load, other) in [(both, Failure::FlangeAndBolt), (flange, Failure::Flange)] {
            if load < total {
                (total, failure) = (load, other);
            }
        }
        Ok(TeeStrength {
            flange,
            flange_and_bolt: both,
            bolt: self.bolt,
            total,
            failure,
        })
    }

    /// Forces under a load with the least prying that keeps the stem within its moment.
    ///
    /// It is the prying at the plastic limit. A bolt that has to stay elastic, as in fatigue,
    /// can take more: see [`ElasticTee`].
    ///
    /// # Errors
    /// As [`Self::strength`], and `ENG-E-0010` for a load that is negative or past it.
    pub fn at(&self, load: Real) -> EResult<Prying> {
        let strength = self.strength()?.total;
        if not_negative(load, "load per bolt (N)")? > strength * (1.0 + 1e-9) {
            return Err(invalid(format!(
                "The load per bolt passes the strength of the T-stub, {strength} N."
            )));
        }
        let prying = ((load * self.arm - self.stem) / self.overhang).max(0.0);
        Ok(forces(load, prying, self.arm, self.overhang))
    }

    /// As [`Self::at`], for any load. Past the strength, prying stops when the flange yields at
    /// the bolt line, so the force of the bolt keeps growing with the load.
    ///
    /// # Errors
    /// As [`Self::strength`], and `ENG-E-0010` for a negative load.
    pub fn under(&self, load: Real) -> EResult<Prying> {
        self.check()?;
        not_negative(load, "load per bolt (N)")?;
        let most = self.bolt_line / self.overhang;
        let prying = ((load * self.arm - self.stem) / self.overhang).clamp(0.0, most);
        Ok(forces(load, prying, self.arm, self.overhang))
    }

    fn check(&self) -> EResult<()> {
        positive(self.arm, "arm of the T-stub (m)")?;
        positive(self.overhang, "overhang of the T-stub (m)")?;
        positive(self.stem, "plastic moment at the stem (N·m)")?;
        not_negative(self.bolt_line, "plastic moment at the bolt line (N·m)")?;
        positive(self.bolt, "bolt strength (N)").map(|_| ())
    }
}

/// Half of a T-stub, for one bolt, elastic and with its support rigid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElasticTee {
    /// From the stem to the bolt, m.
    pub arm: Real,
    /// From the bolt to the edge that presses, m.
    pub overhang: Real,
    /// Bending stiffness `E I` of the flange, N·m².
    pub bending: Real,
    /// Axial stiffness of the bolt, N/m. A preloaded bolt that has not separated is much
    /// stiffer than its shank alone.
    pub bolt: Real,
}

impl ElasticTee {
    /// T-stub with a flange of a `thickness` and a `length` per bolt, m, and a `modulus`, Pa.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values of the flange that are not positive.
    pub fn flange(
        [arm, overhang]: [Real; 2],
        [length, thickness]: [Real; 2],
        modulus: Real,
        bolt: Real,
    ) -> EResult<Self> {
        let t = positive(thickness, "flange thickness (m)")?;
        let inertia = positive(length, "length of flange per bolt (m)")? * t * t * t / 12.0;
        Ok(Self {
            arm,
            overhang,
            bending: positive(modulus, "modulus of the flange (Pa)")? * inertia,
            bolt,
        })
    }

    /// Forces under a load, N, and how much the stem opens, m.
    ///
    /// Prying is zero when the bolt stretches more than the edge would sink; so it is for a
    /// flange that is stiff enough.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for a T-stub with values that are not positive, or a load
    /// that is not finite or is negative.
    pub fn at(&self, load: Real) -> EResult<(Prying, Real)> {
        for (value, name) in [
            (self.arm, "arm of the T-stub (m)"),
            (self.overhang, "overhang of the T-stub (m)"),
            (self.bending, "bending stiffness of the flange (N·m²)"),
            (self.bolt, "bolt stiffness (N/m)"),
        ] {
            positive(value, name)?;
        }
        not_negative(load, "load per bolt (N)")?;
        let (m, n, ei, k) = (self.arm, self.overhang, self.bending, self.bolt);
        // The edge does not move: stretch of the bolt, less what the slope at the bolt sinks
        // the edge, plus what prying bends the overhang.
        let share = (n * m * m / (2.0 * ei) - 1.0 / k)
            / (1.0 / k + n * n * m / ei + n * n * n / (3.0 * ei));
        let state = forces(load, load * share.max(0.0), m, n);
        let opening = state.bolt / k + (state.stem * m * m / 2.0 - load * m * m * m / 6.0) / ei;
        Ok((state, opening))
    }

    /// Stiffness of this half, N/m: load over opening. Both halves of a T-stub add up.
    ///
    /// # Errors
    /// As [`Self::at`].
    pub fn stiffness(&self) -> EResult<Real> {
        let (_, opening) = self.at(1.0)?;
        finite(1.0 / opening, "stiffness of the T-stub (N/m)")
    }
}
