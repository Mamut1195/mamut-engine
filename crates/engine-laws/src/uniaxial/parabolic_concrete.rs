//! Concrete in compression: parabola, straight softening, constant residual, and unloading.
//!
//! Own derivation in `provenance/ENG-SEC-003.md`.

use super::UniaxialFactory;
use crate::{finite, positive, vector, LawDescriptor};
use engine_contracts::{UniaxialLaw, UniaxialResponse};
use engine_core::{ContractId, EResult, EngineError, Real};
use std::sync::Arc;

/// Parabolic concrete descriptor, method 0.1.0.
pub const PARABOLIC_CONCRETE: LawDescriptor = LawDescriptor {
    kind: "concrete.parabolic",
    contract: ContractId::new("uniaxial", 1, 0),
    version: (0, 1, 0),
};

/// Parameters of [`ParabolicConcrete`]: positive magnitudes, although they are compressive.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParabolicConcreteParams {
    /// Strength fc, Pa.
    pub fc: Real,
    /// Strain at the strength.
    pub ec0: Real,
    /// Stress kept after crushing, Pa: from 0 to fc.
    pub fcu: Real,
    /// Strain where the residual stress starts, greater than `ec0`.
    pub ecu: Real,
}

/// Factory for [`ParabolicConcrete`].
#[derive(Clone, Copy, Debug, Default)]
pub struct ParabolicConcreteFactory;

impl UniaxialFactory for ParabolicConcreteFactory {
    type Params = ParabolicConcreteParams;

    fn descriptor(&self) -> LawDescriptor {
        PARABOLIC_CONCRETE
    }

    fn build(&self, params: Self::Params) -> EResult<Box<dyn UniaxialLaw>> {
        Ok(Box::new(ParabolicConcrete::new(params)?))
    }
}

/// Concrete without tensile strength, tension-positive.
///
/// With x = −ε/ec0, σ = −fc x (2 − x) up to ec0; then a straight line down to fcu at ecu;
/// then −fcu. History is `[ε_min]`, the greatest compression reached. Above it the law
/// follows a line of slope 2 fc/ec0, the initial modulus, until zero stress, and stays at
/// zero: the crack opens and closes without stress. Reloading retraces the line.
///
/// ```
/// use engine_contracts::UniaxialLaw;
/// use engine_laws::uniaxial::{ParabolicConcrete, ParabolicConcreteParams};
/// let law = ParabolicConcrete::new(ParabolicConcreteParams {
///     fc: 25e6, ec0: 0.002, fcu: 5e6, ecu: 0.006,
/// })?;
/// let peak = law.respond(-0.002, &law.initial_state())?;
/// assert_eq!(peak.stress, -25e6);
/// // Unloads 25 MPa in 0.001 and then carries nothing.
/// assert!(law.respond(-0.001, &peak.trial_state)?.stress.abs() < 1.0);
/// assert_eq!(law.respond(-0.0005, &peak.trial_state)?.stress, 0.0);
/// # Ok::<(), engine_core::EngineError>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParabolicConcrete {
    params: ParabolicConcreteParams,
    modulus: Real,
}

impl ParabolicConcrete {
    /// ENG-E-0010 for parameters out of range; ENG-E-0008 for nonfinite values.
    pub fn new(params: ParabolicConcreteParams) -> EResult<Self> {
        positive(params.fc, "fc (Pa)")?;
        positive(params.ec0, "ec0")?;
        finite(params.fcu, "fcu (Pa)")?;
        finite(params.ecu, "ecu")?;
        if !(0.0..=params.fc).contains(&params.fcu) || params.ecu <= params.ec0 {
            return Err(EngineError::new(
                "ENG-E-0010",
                "Concrete requires 0 ≤ fcu ≤ fc and ecu > ec0; all are positive magnitudes.",
            ));
        }
        Ok(Self {
            params,
            modulus: finite(2.0 * params.fc / params.ec0, "Initial modulus (Pa)")?,
        })
    }

    /// Validated parameters.
    pub fn params(&self) -> &ParabolicConcreteParams {
        &self.params
    }

    /// Stress and tangent for a strain that had not been reached before.
    fn envelope(&self, strain: Real) -> (Real, Real) {
        let ParabolicConcreteParams { fc, ec0, fcu, ecu } = self.params;
        let compression = -strain;
        if compression <= ec0 {
            let x = compression / ec0;
            (-fc * (x * (2.0 - x)), self.modulus * (1.0 - x))
        } else if compression < ecu {
            let slope = (fc - fcu) / (ecu - ec0);
            (-(fc - slope * (compression - ec0)), -slope)
        } else {
            (-fcu, 0.0)
        }
    }
}

impl UniaxialLaw for ParabolicConcrete {
    fn kind(&self) -> &'static str {
        PARABOLIC_CONCRETE.kind
    }

    fn contract(&self) -> ContractId {
        PARABOLIC_CONCRETE.contract
    }

    fn state_len(&self) -> usize {
        1
    }

    fn initial_state(&self) -> Vec<Real> {
        vec![0.0]
    }

    fn initial_tangent(&self) -> Real {
        self.modulus
    }

    fn respond(&self, strain: Real, committed: &[Real]) -> EResult<UniaxialResponse> {
        let mut trial_state = vec![0.0];
        let [stress, tangent] = self.respond_into(strain, committed, &mut trial_state)?;
        Ok(UniaxialResponse {
            stress,
            tangent,
            trial_state,
        })
    }

    fn respond_into(
        &self,
        strain: Real,
        committed: &[Real],
        trial: &mut [Real],
    ) -> EResult<[Real; 2]> {
        vector(committed, 1, "Accepted history [ε_min]")?;
        finite(strain, "ε")?;
        let reached = committed[0];
        if reached > 0.0 {
            return Err(EngineError::new(
                "ENG-E-0010",
                "ε_min must not be positive.",
            ));
        }
        let (stress, tangent) = if strain < reached {
            self.envelope(strain)
        } else {
            let line = self.envelope(reached).0 + self.modulus * (strain - reached);
            // The virgin origin belongs to the line: a new section has its full stiffness.
            if line < 0.0 || strain == reached {
                (line, self.modulus)
            } else {
                (0.0, 0.0)
            }
        };
        trial.copy_from_slice(&[strain.min(reached)]);
        Ok([finite(stress, "σ (Pa)")?, tangent])
    }

    fn over_length(&self, ratio: Real) -> EResult<Option<Arc<dyn UniaxialLaw>>> {
        positive(ratio, "Length ratio")?;
        let ParabolicConcreteParams { ec0, ecu, .. } = self.params;
        let ecu = ec0 + (ecu - ec0) * ratio;
        Ok(Some(Arc::new(Self::new(ParabolicConcreteParams {
            ecu,
            ..self.params
        })?)))
    }

    fn written_strain(&self, strain: Real, ratio: Real) -> Real {
        // Only what goes past the peak is longer.
        match -strain - self.params.ec0 {
            past if past > 0.0 => -self.params.ec0 - past / ratio,
            _ => strain,
        }
    }
}
