//! Steel of an anchor with tension, shear, and the bending of a shear away from the concrete.
use super::{Check, Limit, Quantity};
use crate::shares::combined;
use crate::{finite, invalid, not_negative, positive};
use engine_core::{EResult, Real};

/// Bending of a rod between the concrete and where the plate or a welded washer pushes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RodBending {
    /// Between both sections, m.
    pub arm: Real,
    /// How many times less than `shear × arm` the moment is: 1 for a rod free to turn at the
    /// plate and 2 for one held at both ends, as by a washer and its nut.
    pub restraint: Real,
    /// Moment that the rod resists alone, N·m.
    pub moment: Real,
}

/// Strengths of a rod, with every factor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rod {
    /// Tension, N.
    pub tension: Real,
    /// Shear, N.
    pub shear: Real,
    /// Exponent of the shares of tension and shear; see [`combined`].
    pub exponent: Real,
    /// With a gap or a welded washer.
    pub bending: Option<RodBending>,
}

impl Rod {
    /// Checks of the anchor at a place under a tension and a shear, N. The bending takes part of
    /// the tension strength: `((T/Tr + M/Mr)ᵉ + (V/Vr)ᵉ)^(1/e)`.
    ///
    /// # Errors
    /// `ENG-E-0008` or `ENG-E-0010` for strengths that are not positive, a negative force, an
    /// exponent below 1, or a restraint out of 1 to 2.
    pub fn checks(&self, index: usize, tension: Real, shear: Real) -> EResult<Vec<Check>> {
        positive(self.tension, "tension strength of the anchor (N)")?;
        positive(self.shear, "shear strength of the anchor (N)")?;
        not_negative(tension, "anchor tension (N)")?;
        not_negative(shear, "anchor shear (N)")?;
        let mut found = vec![
            Check::new(
                Limit::AnchorTension,
                index,
                Quantity::Force,
                [tension, self.tension],
            ),
            Check::new(
                Limit::AnchorShear,
                index,
                Quantity::Force,
                [shear, self.shear],
            ),
        ];
        let mut along = tension / self.tension;
        if let Some(bending) = &self.bending {
            positive(bending.arm, "arm of the shear (m)")?;
            positive(bending.moment, "bending strength of the anchor (N·m)")?;
            let restraint = finite(bending.restraint, "restraint of the anchor")?;
            if !(1.0..=2.0).contains(&restraint) {
                return Err(invalid("The restraint of the anchor goes from 1 to 2."));
            }
            let moment = shear * bending.arm / restraint;
            along += moment / bending.moment;
            let of = [moment, bending.moment];
            found.push(Check::new(
                Limit::AnchorBending,
                index,
                Quantity::Moment,
                of,
            ));
        }
        let used = combined(&[along, shear / self.shear], self.exponent)?;
        let of = [used, 1.0];
        found.push(Check::new(
            Limit::AnchorCombined,
            index,
            Quantity::Ratio,
            of,
        ));
        Ok(found)
    }
}
