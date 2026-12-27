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

/// Bolt that holds its joint by friction, with every factor of the code.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slip {
    /// Tension of the tightened bolt, N.
    pub pretension: Real,
    /// Force in the plane that it holds without other tension, N: friction, pretension, and
    /// surfaces, with their factors.
    pub strength: Real,
    /// Part of an applied tension that the clamping loses; 1 in theory.
    pub loss: Real,
}

impl Slip {
    /// Bolt with a coefficient of friction on some `surfaces`, and one more factor.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for values that are not positive.
    pub fn new(
        pretension: Real,
        friction: Real,
        surfaces: usize,
        factor: Real,
        loss: Real,
    ) -> EResult<Self> {
        positive(pretension, "pretension (N)")?;
        positive(friction, "coefficient of friction")?;
        positive(factor, "slip factor")?;
        positive(loss, "loss of clamping")?;
        if surfaces == 0 {
            return Err(invalid("A joint slips on at least one surface."));
        }
        Ok(Self {
            pretension,
            strength: factor * friction * pretension * surfaces as Real,
            loss,
        })
    }

    /// Shear and tension that count, N, and the part of the strength that both use. The tension
    /// takes clamping away, so the parts add up.
    pub fn used(&self, force: [Real; 3]) -> ([Real; 2], Real) {
        let shear = math::hypot(force[0], force[1]);
        let tension = self.loss * force[2].max(0.0);
        let used = shear / self.strength + tension / self.pretension;
        ([shear, tension], used)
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
