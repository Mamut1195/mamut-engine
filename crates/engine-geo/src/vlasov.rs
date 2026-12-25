//! Two parameters of an elastic layer under a slab, after Vlasov and Leont'ev.
//!
//! The layer, on a rigid base, only moves vertically and as `w(x, y) ψ(z)`, with
//! `ψ = sinh[γ(1 − z/H)]/sinh γ`. Its energy is then that of ground that presses with
//! `k w − G ∇²w`:
//!
//! - `k = E(1−ν)/[(1+ν)(1−2ν)] ∫ψ'² dz`, N/m³;
//! - `G = E/[2(1+ν)] ∫ψ² dz`, N/m.
//!
//! Blocking the horizontal motion makes the layer stiffer than it is, more so as ν nears 0.5,
//! where `k` has no limit. [`raft`](crate::raft) does not have that defect.
use crate::settlement::Elastic;
use engine_core::math;
use engine_core::{EResult, EngineError, Real};

/// Homogeneous elastic layer on a rigid base.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    /// Thickness `H`, m.
    pub thickness: Real,
    /// Its soil; Poisson's ratio must be below 0.5.
    pub soil: Elastic,
}

/// Ground of two parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TwoParameters {
    /// Modulus of subgrade reaction `k`, N/m³.
    pub modulus: Real,
    /// Shear stiffness `G`, N/m.
    pub shear: Real,
}

fn invalid(message: &str) -> EngineError {
    EngineError::new("ENG-E-0010", format!("Vlasov: {message}"))
}

fn finite(value: Real) -> EResult<Real> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(EngineError::new(
            "ENG-E-0008",
            "Vlasov: a value is not finite; check the layer and the decay.",
        ))
    }
}

impl Layer {
    fn check(&self) -> EResult<()> {
        let Elastic { modulus, poisson } = self.soil;
        for value in [self.thickness, modulus, poisson] {
            finite(value)?;
        }
        if self.thickness <= 0.0 || modulus <= 0.0 || !(0.0..0.5).contains(&poisson) {
            return Err(invalid(
                "requires a positive thickness and modulus and Poisson's ratio from 0 to less \
                 than 0.5; saturated clay without drainage does not fit this model.",
            ));
        }
        Ok(())
    }

    /// Parameters for a decay `γ ≥ 0`. With zero the settlement falls in a straight line, right
    /// for a layer thin against the slab.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite; `ENG-E-0010` for data out of range.
    pub fn parameters(&self, decay: Real) -> EResult<TwoParameters> {
        self.check()?;
        if finite(decay)? < 0.0 {
            return Err(invalid("the decay must not be negative."));
        }
        let Elastic { modulus, poisson } = self.soil;
        let confined = modulus * (1.0 - poisson) / ((1.0 + poisson) * (1.0 - 2.0 * poisson));
        // H ∫ψ'² dz and ∫ψ² dz / H.
        let square = decay * decay;
        let [stretch, shift] = if decay < 0.03 {
            // Series, because the closed forms subtract nearly equal numbers.
            [
                1.0 + square * square / 45.0,
                1.0 / 3.0 - 2.0 * square / 45.0 + 2.0 * square * square / 315.0,
            ]
        } else {
            let cotangent = 1.0 / math::tanh(decay);
            // γ/sinh²γ, written so that a large decay does not overflow.
            let fall = math::exp(-decay);
            let rest = 4.0 * decay * fall * fall / math::powi(1.0 - fall * fall, 2);
            [
                decay / 2.0 * (cotangent + rest),
                (cotangent - rest) / (2.0 * decay),
            ]
        };
        Ok(TwoParameters {
            modulus: finite(confined / self.thickness * stretch)?,
            shear: finite(modulus / (2.0 * (1.0 + poisson)) * self.thickness * shift)?,
        })
    }

    /// Decay that a settlement asks for, from `∫|∇w|² dA` over `∫w² dA`, 1/m², both over all
    /// the ground, beyond the slab too: `(γ/H)² = (1−2ν)/[2(1−ν)] · ratio`.
    ///
    /// Repeating slab, integrals, decay, and parameters until `γ` stays gives the modified model
    /// of Vallabhan and Das, without a decay to guess.
    ///
    /// # Errors
    /// As [`Self::parameters`].
    pub fn decay(&self, ratio: Real) -> EResult<Real> {
        self.check()?;
        if finite(ratio)? < 0.0 {
            return Err(invalid("the ratio of the integrals must not be negative."));
        }
        let poisson = self.soil.poisson;
        let soft = (1.0 - 2.0 * poisson) / (2.0 * (1.0 - poisson));
        finite(self.thickness * math::sqrt(soft * ratio))
    }
}
