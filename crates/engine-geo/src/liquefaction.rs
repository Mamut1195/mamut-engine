//! Liquefaction of level ground by the simplified procedure of Seed and Idriss.
//!
//! # Units and signs
//!
//! Unprefixed SI: m, Pa, m/s. Depth is positive downward and stresses are positive in
//! compression. Accelerations are fractions of gravity, and the fines content is a fraction from
//! 0 to 1, not a percentage. Nothing is factored.
//!
//! # Pieces
//!
//! - [`Demand`] is a point of the ground in an earthquake. Its cyclic stress ratio is
//!   `CSR = 0.65·a·(σv/σ'v)·rd`.
//! - One function for each correlation, with the name of its authors. Each one turns a field test
//!   into a cyclic resistance ratio and gives an [`Assessment`]:
//!   [`youd_spt`], [`youd_cpt`], [`andrus_stokoe`], [`boulanger_idriss_spt`] and
//!   [`boulanger_idriss_cpt`].
//! - [`potential_index`] adds the factors of safety of a profile in the index of Iwasaki.
//! - [`reconsolidation`] gives the strains and the settlement afterwards.
//!
//! Every correlation comes with its own stress reduction, overburden and magnitude factors, and
//! its curve was fitted with them. They cannot be mixed, so no function here offers the pieces
//! apart. All were fitted to level or almost level ground, Holocene sands and depths under 15 m
//! or so: static shear under slopes and buildings, old deposits and gravels are outside.
//!
//! Formulas, sources and limits are in `provenance/ENG-GEO-018.md`.
//!
//! ```
//! use engine_geo::liquefaction::*;
//! // Sand with 3 % of fines, 4.4 m deep, in an earthquake of magnitude 7.6 with 0.162 g.
//! let demand = Demand {
//!     depth: 4.4,
//!     total_stress: 82e3,
//!     effective_stress: 49e3,
//!     acceleration: 0.162,
//!     magnitude: 7.6,
//!     reduction: None,
//! };
//! let sand = boulanger_idriss_cpt(&demand, 3.98e6, 0.03)?;
//! assert!((sand.stress_ratio - 0.170).abs() < 1e-3);
//! assert!(sand.factor().unwrap() < 1.0); // it liquefied
//! # Ok::<(), engine_core::EngineError>(())
//! ```
use engine_core::{EResult, EngineError, Real};

mod andrus_stokoe;
mod boulanger_idriss;
mod potential;
mod reconsolidation;
mod youd;

pub use andrus_stokoe::{andrus_stokoe, ShearWave};
pub use boulanger_idriss::{boulanger_idriss_cpt, boulanger_idriss_spt};
pub use potential::{potential_index, PotentialLayer};
pub use reconsolidation::{reconsolidation, Density, SandLayer, Settlement, Strain};
pub use youd::{youd_cpt, youd_spt, MagnitudeScaling, YoudFactors};

/// Reference stress of all the correlations, Pa.
const REFERENCE: Real = 100e3;

/// Point of the ground and the earthquake that shakes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Demand {
    /// Depth below the ground surface, m.
    pub depth: Real,
    /// Total vertical stress, Pa.
    pub total_stress: Real,
    /// Effective vertical stress during the earthquake, Pa, not above the total one.
    pub effective_stress: Real,
    /// Peak horizontal acceleration at the ground surface, as if nothing liquefied, over gravity.
    pub acceleration: Real,
    /// Moment magnitude, from 5 to 9.
    pub magnitude: Real,
    /// Stress reduction with depth, such as the one of a site response analysis; `None` takes
    /// the expression of the correlation, which is an error below the depth it reaches.
    pub reduction: Option<Real>,
}

impl Demand {
    fn check(&self) -> EResult<()> {
        not_negative(self.depth, "depth (m)")?;
        positive(self.total_stress, "total stress (Pa)")?;
        if positive(self.effective_stress, "effective stress (Pa)")? > self.total_stress {
            return Err(invalid(
                "the effective stress is above the total one; give the total stress with the \
                 water in the soil.",
            ));
        }
        positive(self.acceleration, "acceleration over gravity")?;
        if !(5.0..=9.0).contains(&finite(self.magnitude, "magnitude")?) {
            return Err(invalid(
                "the magnitude must be from 5 to 9; no correlation has data outside.",
            ));
        }
        if let Some(rd) = self.reduction {
            positive(rd, "stress reduction")?;
        }
        Ok(())
    }

    /// The stress reduction given, or the one of a correlation down to `limit`, m.
    fn reduction(&self, limit: Real, own: impl Fn(Real) -> Real) -> EResult<Real> {
        match self.reduction {
            Some(rd) => Ok(rd),
            None if self.depth <= limit => Ok(own(self.depth)),
            None => Err(invalid(format!(
                "the stress reduction of this correlation ends at {limit} m; give the one of a \
                 site response analysis."
            ))),
        }
    }

    /// Ends an assessment once the correlation has given its factors.
    fn assess(
        &self,
        reduction: Real,
        test: Normalized,
        resistance: Resistance,
    ) -> EResult<Assessment> {
        let ratio = 0.65 * self.acceleration * (self.total_stress / self.effective_stress);
        let resistance = match resistance {
            Resistance::Ratio(r) => Resistance::Ratio(finite(
                r * test.magnitude_factor * test.overburden_factor,
                "resistance ratio",
            )?),
            other => other,
        };
        Ok(Assessment {
            reduction,
            stress_ratio: finite(ratio * reduction, "stress ratio")?,
            normalized: test.normalized,
            clean_sand: test.clean_sand,
            magnitude_factor: test.magnitude_factor,
            overburden_factor: test.overburden_factor,
            resistance,
        })
    }
}

/// What a correlation makes of a field test before its curve.
struct Normalized {
    normalized: Real,
    clean_sand: Real,
    magnitude_factor: Real,
    overburden_factor: Real,
}

/// Resistance of the soil to the earthquake of a [`Demand`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Resistance {
    /// Cyclic resistance ratio for this magnitude and this effective stress.
    Ratio(Real),
    /// Too dense: the test is beyond the end of the curve, and the soil does not liquefy.
    Dense,
    /// The cone finds a clay. It does not liquefy as a sand, but it may soften: check it with a
    /// sample and a method for clays.
    Clay,
}

/// Result of a correlation at a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Assessment {
    /// Stress reduction with depth, `rd`.
    pub reduction: Real,
    /// Cyclic stress ratio of the earthquake, not corrected by magnitude or overburden.
    pub stress_ratio: Real,
    /// Test brought to an effective stress of 100 kPa: blows, tip resistance over 100 kPa, or
    /// velocity in m/s.
    pub normalized: Real,
    /// The same for the clean sand with the same resistance; the abscissa of the curve.
    pub clean_sand: Real,
    /// Magnitude factor, 1 for a magnitude of 7.5.
    pub magnitude_factor: Real,
    /// Overburden factor, 1 for an effective stress of 100 kPa.
    pub overburden_factor: Real,
    /// Resistance, with both factors in it.
    pub resistance: Resistance,
}

impl Assessment {
    /// Factor of safety, resistance over stress; `None` if the soil is too dense or is a clay.
    pub fn factor(&self) -> Option<Real> {
        match self.resistance {
            Resistance::Ratio(r) => Some(r / self.stress_ratio),
            Resistance::Dense | Resistance::Clay => None,
        }
    }
}

/// Checks a fines content and returns it as a percentage, as the correlations take it.
fn fines_percentage(fraction: Real) -> EResult<Real> {
    if (0.0..=1.0).contains(&finite(fraction, "fines content")?) {
        Ok(100.0 * fraction)
    } else {
        Err(invalid(
            "the fines content must be a fraction from 0 to 1, not a percentage.",
        ))
    }
}

fn invalid(message: impl std::fmt::Display) -> EngineError {
    EngineError::new("ENG-E-0010", format!("Liquefaction: {message}"))
}

fn finite(value: Real, name: &str) -> EResult<Real> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(EngineError::new(
            "ENG-E-0008",
            format!("Liquefaction: {name} must be finite."),
        ))
    }
}

fn positive(value: Real, name: &str) -> EResult<Real> {
    if finite(value, name)? > 0.0 {
        Ok(value)
    } else {
        Err(invalid(format!("{name} must be positive.")))
    }
}

fn not_negative(value: Real, name: &str) -> EResult<Real> {
    if finite(value, name)? >= 0.0 {
        Ok(value)
    } else {
        Err(invalid(format!("{name} must not be negative.")))
    }
}
