//! Drucker–Prager plasticity without hardening.
use crate::law::{LawResponse, SolidLaw};
use crate::plastic::{check_factor, Base, Strength, STATE_LEN};
use crate::principal::PrincipalResponse;
use crate::voigt::{Tangent, Voigt};
use crate::{finite, invalid};
use engine_core::math;
use engine_core::{EResult, Real};
use std::sync::Arc;

/// Cone `√J2 + friction · p = cohesion`, with `p` the mean stress, tension positive.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cone {
    /// Slope of the cone, zero or greater.
    pub friction: Real,
    /// Slope of the plastic potential: volume gained per unit of plastic shear, from 0 to
    /// `friction`.
    pub dilatancy: Real,
    /// `√J2` at zero mean stress, Pa.
    pub cohesion: Real,
}

impl Cone {
    /// Through the edges of the Mohr–Coulomb pyramid with the strength of a triaxial
    /// compression test. It overestimates every other state: unsafe for slopes and footings.
    pub fn compression(strength: &Strength) -> EResult<Self> {
        Self::through_edges(strength, -1.0)
    }
    /// Through the edges with the strength in triaxial extension.
    pub fn extension(strength: &Strength) -> EResult<Self> {
        Self::through_edges(strength, 1.0)
    }
    fn through_edges(strength: &Strength, side: Real) -> EResult<Self> {
        strength.check()?;
        let slope = |angle: Real| {
            let sin = math::sin(angle);
            6.0 * sin / (math::sqrt(3.0) * (3.0 + side * sin))
        };
        let (sin, cos) = math::sin_cos(strength.friction);
        Ok(Self {
            friction: slope(strength.friction),
            dilatancy: slope(strength.dilatancy),
            cohesion: 6.0 * strength.cohesion * cos / (math::sqrt(3.0) * (3.0 + side * sin)),
        })
    }
    /// Collapses in plane strain at the same load as Mohr–Coulomb if the dilatancy equals the
    /// friction; approximate with less dilatancy.
    pub fn plane_strain(strength: &Strength) -> EResult<Self> {
        strength.check()?;
        let share = |angle: Real| {
            let tan = math::tan(angle);
            (tan, 3.0 / math::sqrt(9.0 + 12.0 * tan * tan))
        };
        let (tan, factor) = share(strength.friction);
        let (tan_dilatancy, factor_dilatancy) = share(strength.dilatancy);
        Ok(Self {
            friction: tan * factor,
            dilatancy: tan_dilatancy * factor_dilatancy,
            cohesion: strength.cohesion * factor,
        })
    }
}

/// Elastic up to a Drucker–Prager cone and perfectly plastic beyond. Smooth but for its apex,
/// it ignores how the strength of soil depends on the intermediate stress: choose the
/// [`Cone`] for the problem, or use [`crate::MohrCoulomb`].
///
/// The return is exact, in closed form, to the side or the apex of the cone.
/// History: plastic strain in the six components, and its accumulated size.
#[derive(Clone, Debug)]
pub struct DruckerPrager {
    base: Base,
    e: Real,
    nu: Real,
    cone: Cone,
}

impl DruckerPrager {
    /// E > 0 in Pa, −1 < ν < 0.5.
    pub fn new(e: Real, nu: Real, cone: Cone) -> EResult<Self> {
        let Cone {
            friction,
            dilatancy,
            cohesion,
        } = cone;
        finite(&[friction, dilatancy, cohesion], "Cone")?;
        if friction < 0.0
            || cohesion < 0.0
            || friction + cohesion == 0.0
            || !(0.0..=friction).contains(&dilatancy)
        {
            return Err(invalid(
                "Cone: requires friction and cohesion zero or greater, one of them above zero, and dilatancy from 0 to the friction.",
            ));
        }
        Ok(Self {
            base: Base::new(e, nu)?,
            e,
            nu,
            cone,
        })
    }

    /// Returns a principal stress that is outside; None if it is inside.
    fn plastic(&self, trial: &[Real; 3]) -> Option<PrincipalResponse> {
        let Cone {
            friction,
            dilatancy,
            cohesion,
        } = self.cone;
        let (g, k) = (self.base.shear, self.base.bulk);
        let mean = (trial[0] + trial[1] + trial[2]) / 3.0;
        let deviator = trial.map(|s| s - mean);
        let q = math::sqrt(0.5 * deviator.iter().map(|s| s * s).sum::<Real>());
        let excess = q + friction * mean - cohesion;
        if excess <= 1e-14 * (q + friction * mean.abs() + cohesion) {
            return None;
        }
        let stiffness = g + k * friction * dilatancy;
        let flow = excess / stiffness;
        let left = 1.0 - g * flow / q;
        if q == 0.0 || left < 0.0 {
            return Some(PrincipalResponse {
                stress: [cohesion / friction; 3],
                tangent: [[0.0; 3]; 3],
            });
        }
        let mean = mean - k * dilatancy * flow;
        Some(PrincipalResponse {
            stress: deviator.map(|s| left * s + mean),
            tangent: std::array::from_fn(|i| {
                std::array::from_fn(|j| {
                    // Derivatives of q, the flow, the share left, and the mean with strain j.
                    let dq = g * deviator[j] / q;
                    let dflow = (dq + friction * k) / stiffness;
                    let dleft = -g * dflow / q + g * flow / (q * q) * dq;
                    let own = if i == j { 2.0 / 3.0 } else { -1.0 / 3.0 };
                    2.0 * g * left * own + deviator[i] * dleft + k - k * dilatancy * dflow
                })
            }),
        })
    }
}

impl SolidLaw for DruckerPrager {
    fn kind(&self) -> &'static str {
        "solid.drucker_prager"
    }
    fn elastic(&self) -> &Tangent {
        self.base.stiffness()
    }
    fn state_len(&self) -> usize {
        STATE_LEN
    }
    fn respond(
        &self,
        strain: &Voigt,
        committed: &[Real],
        trial: &mut [Real],
    ) -> EResult<LawResponse> {
        self.base
            .respond(strain, committed, trial, |s| self.plastic(s))
    }
    /// Divides the three constants of the cone.
    fn with_strength_divided_by(&self, factor: Real) -> EResult<Option<Arc<dyn SolidLaw>>> {
        check_factor(factor)?;
        let cone = Cone {
            friction: self.cone.friction / factor,
            dilatancy: self.cone.dilatancy / factor,
            cohesion: self.cone.cohesion / factor,
        };
        Ok(Some(Arc::new(Self::new(self.e, self.nu, cone)?)))
    }
}
