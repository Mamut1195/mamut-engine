//! Strength of one connector against its elastic force.
use crate::model::Weld;
use crate::shares::combined;
use crate::{invalid, positive};
use engine_core::math;
use engine_core::{EResult, Real};

/// Strengths of a bolt that the caller takes from its code, with any factor, N.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoltStrength {
    /// Over all its shear planes.
    pub shear: Option<Real>,
    /// Along z. A push along z does not use it.
    pub tension: Option<Real>,
    /// Exponent of [`combined`] for both at once.
    pub exponent: Real,
}

impl BoltStrength {
    /// Share of the strength that a force uses: up to 1 the bolt resists.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for strengths that are not positive, or a force without its
    /// strength.
    pub fn used(&self, force: [Real; 3]) -> EResult<Real> {
        let share = |force: Real, strength: Option<Real>, name: &str| match strength {
            Some(strength) => Ok(force / positive(strength, &format!("{name} strength (N)"))?),
            None if force == 0.0 => Ok(0.0),
            None => Err(invalid(format!(
                "A bolt has {name} without a {name} strength."
            ))),
        };
        let shear = share(math::hypot(force[0], force[1]), self.shear, "shear")?;
        let tension = share(force[2].max(0.0), self.tension, "tension")?;
        combined(&[shear, tension], self.exponent)
    }
}

/// Share of a stress on the throat, Pa, that a weld uses, from its forces per length at both
/// ends, N/m. The force is linear between them, so its largest size is at one.
///
/// # Errors
/// `ENG-E-0008` or `ENG-E-0010` for a stress that is not positive.
pub fn weld_used(weld: &Weld, ends: &[[Real; 3]; 2], stress: Real) -> EResult<Real> {
    let strength = positive(stress, "weld strength (Pa)")? * weld.throat;
    Ok(weld_peak(ends) / strength)
}

/// Largest force per length of a weld, N/m, from those at both ends.
pub fn weld_peak(ends: &[[Real; 3]; 2]) -> Real {
    let peak = ends.iter().map(|f| crate::search::norm(*f));
    peak.fold(0.0, Real::max)
}
