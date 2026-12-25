//! What the perfectly plastic laws share: strength data, history, and strain bookkeeping.
use crate::elastic::Elastic;
use crate::law::{LawResponse, SolidLaw};
use crate::principal::{Principal, PrincipalResponse};
use crate::voigt::{dot, inverse, times, Tangent, Voigt};
use crate::{finite, invalid};
use engine_core::math;
use engine_core::{EResult, Real};

/// Strength of a soil, rock, or concrete by friction and cohesion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strength {
    /// Cohesion, Pa.
    pub cohesion: Real,
    /// Friction angle, rad, from 0 to less than π/2.
    pub friction: Real,
    /// Dilatancy angle, rad, from 0 to the friction angle: how much the material swells as
    /// it shears. Equal to the friction the flow is associated and collapse loads are those
    /// of limit analysis, but real soils swell much less.
    pub dilatancy: Real,
}

impl Strength {
    pub(crate) fn check(&self) -> EResult<()> {
        let Self {
            cohesion,
            friction,
            dilatancy,
        } = *self;
        finite(&[cohesion, friction, dilatancy], "Strength")?;
        let right = 0.5 * std::f64::consts::PI;
        if cohesion < 0.0
            || !(0.0..right).contains(&friction)
            || (cohesion == 0.0 && friction == 0.0)
        {
            return Err(invalid(
                "Strength: requires cohesion ≥ 0 and friction from 0 to less than π/2 rad (angles are not in degrees), one of them above zero.",
            ));
        }
        if !(0.0..=friction).contains(&dilatancy) {
            return Err(invalid(
                "Strength: the dilatancy angle must be between 0 and the friction angle.",
            ));
        }
        Ok(())
    }
    /// Strength with associated flow that collapses about like this one, after Davis:
    /// cohesion and tan φ times `cos ψ cos φ / (1 − sin ψ sin φ)`. The same if it is
    /// associated already.
    ///
    /// With much less dilatancy than friction the equations of perfect plasticity may have no
    /// equilibrium, or several, before the body collapses, and the load reached then depends on
    /// the mesh. With this strength the collapse is well defined, a little on the safe side.
    pub fn associated(&self) -> EResult<Self> {
        self.check()?;
        let (sin, cos) = math::sin_cos(self.friction);
        let (swell, cos_swell) = math::sin_cos(self.dilatancy);
        let share = if self.dilatancy == self.friction {
            1.0
        } else {
            cos * cos_swell / (1.0 - sin * swell)
        };
        let friction = math::atan(share * math::tan(self.friction));
        Ok(Self {
            cohesion: share * self.cohesion,
            friction,
            dilatancy: friction,
        })
    }
    /// Cohesion and the tangents of both angles divided by a factor.
    pub(crate) fn divided_by(&self, factor: Real) -> EResult<Self> {
        check_factor(factor)?;
        let reduce = |angle: Real| math::atan(math::tan(angle) / factor);
        Ok(Self {
            cohesion: self.cohesion / factor,
            friction: reduce(self.friction),
            dilatancy: reduce(self.dilatancy),
        })
    }
}

pub(crate) fn check_factor(factor: Real) -> EResult<()> {
    finite(&[factor], "Strength factor")?;
    if factor <= 0.0 {
        return Err(invalid("Strength factor must be greater than zero."));
    }
    Ok(())
}

/// Length of the history: plastic strain and its accumulated size.
pub(crate) const STATE_LEN: usize = 7;

/// Isotropic elasticity with what the return of a stress needs.
#[derive(Clone, Debug)]
pub(crate) struct Base {
    elastic: Elastic,
    compliance: Tangent,
    pub shear: Real,
    pub bulk: Real,
}

impl Base {
    pub fn new(e: Real, nu: Real) -> EResult<Self> {
        let elastic = Elastic::isotropic(e, nu)?;
        let compliance = inverse(elastic.elastic())
            .ok_or_else(|| invalid("Elastic constants: Poisson's ratio is too close to 0.5."))?;
        Ok(Self {
            elastic,
            compliance,
            shear: e / (2.0 * (1.0 + nu)),
            bulk: e / (3.0 * (1.0 - 2.0 * nu)),
        })
    }
    pub fn stiffness(&self) -> &Tangent {
        self.elastic.elastic()
    }
    /// Stiffness between principal strains and stresses.
    pub fn principal(&self) -> [[Real; 3]; 3] {
        let d = self.stiffness();
        std::array::from_fn(|i| std::array::from_fn(|j| d[i][j]))
    }

    /// Integrates a step: `plastic` returns the principal stresses to the yield surface, or is
    /// None if the trial is inside it.
    pub fn respond(
        &self,
        strain: &Voigt,
        committed: &[Real],
        trial: &mut [Real],
        plastic: impl FnOnce(&[Real; 3]) -> Option<PrincipalResponse>,
    ) -> EResult<LawResponse> {
        trial.copy_from_slice(committed);
        let elastic_strain: Voigt = std::array::from_fn(|c| strain[c] - committed[c]);
        let before = times(self.stiffness(), &elastic_strain);
        finite(&before, "Stress")?;
        let principal = Principal::of(&before);
        let Some(response) = plastic(&principal.values) else {
            return Ok(LawResponse {
                stress: before,
                tangent: *self.stiffness(),
                plastic_strain: committed[6],
            });
        };
        let (stress, tangent) = principal.to_global(&response, self.shear);
        let removed: Voigt = std::array::from_fn(|c| before[c] - stress[c]);
        let flow = times(&self.compliance, &removed);
        for (t, f) in trial.iter_mut().zip(&flow) {
            *t += f;
        }
        // √(2/3 ε:ε) of the tensor: shear components are halved and count twice.
        let halved: Voigt = std::array::from_fn(|c| if c < 3 { flow[c] } else { 0.5 * flow[c] });
        trial[6] += math::sqrt(2.0 / 3.0 * dot(&flow, &halved));
        finite(trial, "Plastic strain")?;
        Ok(LawResponse {
            stress,
            tangent,
            plastic_strain: trial[6],
        })
    }
}
