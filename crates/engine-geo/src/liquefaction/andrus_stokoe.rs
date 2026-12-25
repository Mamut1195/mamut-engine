//! Correlation of Andrus and Stokoe with the shear wave velocity.
use super::youd::{reduction, MagnitudeScaling};
use super::{fines_percentage, positive, Assessment, Demand, Normalized, Resistance, REFERENCE};
use engine_core::math;
use engine_core::{EResult, Real};

/// Shear wave velocity of a soil.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShearWave {
    /// Velocity measured in the field, m/s.
    pub velocity: Real,
    /// Fines content, fraction from 0 to 1.
    pub fines: Real,
    /// Factor on the velocity that takes out its cementation and age: 1 for uncemented soils of
    /// the Holocene, less for others.
    pub cementation: Real,
}

/// Andrus and Stokoe, with the shear wave velocity, for uncemented soils of the Holocene.
///
/// The velocity hardly sees thin loose layers and grows with a cementation that the earthquake
/// breaks, so confirm a safe result with a penetration test. Clean-sand velocities over the
/// limit, 200 to 215 m/s by the fines, are [`Resistance::Dense`]. The authors give no overburden
/// factor. `clean_sand` is the velocity on the curve of these fines.
///
/// # Errors
/// `ENG-E-0008` for values that are not finite, and `ENG-E-0010` for a demand, velocity, fines or
/// cementation out of range, or a depth over 23 m without its own stress reduction.
pub fn andrus_stokoe(
    demand: &Demand,
    wave: &ShearWave,
    magnitude: MagnitudeScaling,
) -> EResult<Assessment> {
    demand.check()?;
    positive(wave.velocity, "shear wave velocity (m/s)")?;
    positive(wave.cementation, "cementation factor")?;
    let fines = fines_percentage(wave.fines)?;
    let correction = math::sqrt(math::sqrt(REFERENCE / demand.effective_stress)).min(1.4);
    let normalized = wave.velocity * correction;
    let v = wave.cementation * normalized;
    let limit = 215.0 - 0.5 * (fines.clamp(5.0, 35.0) - 5.0);
    let resistance = if v < limit {
        let t = v / 100.0;
        Resistance::Ratio(0.022 * t * t + 2.8 * (1.0 / (limit - v) - 1.0 / limit))
    } else {
        Resistance::Dense
    };
    let test = Normalized {
        normalized,
        clean_sand: v,
        magnitude_factor: magnitude.factor(demand.magnitude),
        overburden_factor: 1.0,
    };
    demand.assess(reduction(demand)?, test, resistance)
}
