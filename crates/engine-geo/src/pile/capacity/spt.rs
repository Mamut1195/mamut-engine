//! Correlations of driven piles with the blow count of the standard penetration test.
//!
//! Both are for early estimates: the count itself varies a lot between crews and rigs.
//!
//! - Meyerhof (1976), for sand and silt without plasticity, as given in FHWA NHI-05-042,
//!   9.7.1.1a, with the count corrected for the overburden.
//! - Brown (2001), fitted to 71 load tests, as given in FHWA NHI-16-009, 7.2.1.3.5, with the
//!   count at 60 % of the energy and no correction for depth. The same line serves clay and
//!   sand, so it hides the difference between them.
use super::super::check::{non_negative, positive};
use engine_core::{EResult, Real};

const KSF: Real = 47_880.258_980_335_84;

/// How much ground the pile pushes aside.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Displacement {
    /// Closed pipes and solid concrete piles.
    Large,
    /// H piles and other thin sections.
    Small,
}

/// Meyerhof's unit shaft resistance, Pa: 2 kPa per blow, 1 kPa for a small displacement, and at
/// most 100 kPa.
///
/// # Errors
/// `ENG-E-0008` for a count that is not finite; `ENG-E-0010` for a negative one.
pub fn meyerhof_shaft(corrected_blows: Real, displacement: Displacement) -> EResult<Real> {
    non_negative(corrected_blows, "corrected blow count")?;
    let per_blow = match displacement {
        Displacement::Large => 2e3,
        Displacement::Small => 1e3,
    };
    Ok((per_blow * corrected_blows).min(100e3))
}

/// Soil at the toe in [`meyerhof_toe`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grain {
    /// Sand and gravel: at most 400 kPa per blow.
    Sand,
    /// Silt without plasticity: at most 300 kPa per blow.
    Silt,
}

/// Meyerhof's unit toe resistance, Pa: `400 No + 40 (Nb − No) Db/b ≤ 400 Nb` kPa.
///
/// `bearing` is the corrected count around the toe, `above` that of a weaker layer on top, or
/// zero in uniform ground, and `embedment` the depth in the bearing layer, m.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for negative ones or a width that is
/// not positive.
pub fn meyerhof_toe(
    bearing: Real,
    above: Real,
    embedment: Real,
    width: Real,
    grain: Grain,
) -> EResult<Real> {
    non_negative(bearing, "corrected blow count at the toe")?;
    non_negative(above, "corrected blow count above the bearing layer")?;
    non_negative(embedment, "depth in the bearing layer (m)")?;
    positive(width, "pile width (m)")?;
    let limit = match grain {
        Grain::Sand => 400e3,
        Grain::Silt => 300e3,
    };
    // Ten widths are enough to forget the layer above.
    let widths = (embedment / width).min(10.0);
    let grown = 400e3 * above + 40e3 * (bearing - above) * widths;
    Ok(grown.min(limit * bearing))
}

/// Brown's line `τ = factor·(intercept + slope·N60)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrownLine {
    /// Resistance without blows, Pa.
    pub intercept: Real,
    /// Resistance per blow, Pa.
    pub slope: Real,
    /// Installation: 1 for an impact hammer, 0.68 for a vibratory one.
    pub installation: Real,
}

impl BrownLine {
    /// Clay to sand, impact hammer, compression.
    pub const COMPRESSION: Self = Self {
        intercept: 0.555 * KSF,
        slope: 0.040 * KSF,
        installation: 1.0,
    };
    /// Clay to sand, impact hammer, tension.
    pub const TENSION: Self = Self {
        intercept: 0.522 * KSF,
        slope: 0.0376 * KSF,
        installation: 1.0,
    };

    /// Unit shaft resistance, Pa. The count is taken between 3 and 50, as the author does.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for negative ones.
    pub fn shaft(&self, blows: Real) -> EResult<Real> {
        non_negative(self.intercept, "intercept of Brown's line (Pa)")?;
        non_negative(self.slope, "slope of Brown's line (Pa)")?;
        non_negative(self.installation, "installation factor")?;
        let blows = brown_count(blows)?;
        Ok(self.installation * (self.intercept + self.slope * blows))
    }
}

/// Brown's unit toe resistance, Pa: 3.55 ksf (170 kPa) per blow with an impact hammer. The author
/// takes 0.56 of it with a vibratory one, and only 0.42 of it on the plug of a pipe and 0.67 on
/// that of an H pile.
///
/// # Errors
/// `ENG-E-0008` for a count that is not finite; `ENG-E-0010` for a negative one.
pub fn brown_toe(blows: Real) -> EResult<Real> {
    Ok(3.55 * KSF * brown_count(blows)?)
}

fn brown_count(blows: Real) -> EResult<Real> {
    Ok(non_negative(blows, "blow count N60")?.clamp(3.0, 50.0))
}
