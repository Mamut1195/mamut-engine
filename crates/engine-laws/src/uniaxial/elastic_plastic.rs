//! Elastic, perfectly plastic law with its own limit on each side; original derivation.

use crate::{finite, positive, vector, LawDescriptor};
use engine_contracts::{UniaxialLaw, UniaxialResponse};
use engine_core::{ContractId, EResult, EngineError, Real};

/// Descriptor of [`ElasticPlastic`], method 0.1.0.
pub const ELASTIC_PLASTIC: LawDescriptor = LawDescriptor {
    kind: "elastic_plastic",
    contract: ContractId::new("uniaxial", 1, 0),
    version: (0, 1, 0),
};

/// Elastic up to a limit on each side, where the stress stays; it unloads with the elastic
/// modulus. Soil under a footing, or against a pile, resists this way.
///
/// The history is the plastic strain `ε_p`. With `σ_tr = E(ε − ε_p)`, beyond a limit `σ_y` the
/// stress is `σ_y`, and `ε_p' = ε − σ_y/E`. A limit of zero is not plastic: that side lets go
/// with no stress and keeps `ε_p`, so it touches again where it let go, without a gap that grows
/// each cycle.
///
/// ```
/// use engine_contracts::UniaxialLaw;
/// use engine_laws::uniaxial::ElasticPlastic;
/// // Ground that does not pull, and yields at 3 in compression.
/// let law = ElasticPlastic::new(100.0, Some(0.0), Some(3.0))?;
/// let pressed = law.respond(-0.05, &law.initial_state())?;
/// assert_eq!(pressed.stress, -3.0);
/// let lifted = law.respond(0.4, &pressed.trial_state)?;
/// assert_eq!((lifted.stress, &lifted.trial_state), (0.0, &pressed.trial_state));
/// assert!((law.respond(-0.03, &lifted.trial_state)?.stress + 1.0).abs() < 1e-12);
/// # Ok::<(), engine_core::EngineError>(())
/// ```
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElasticPlastic {
    e: Real,
    /// Greatest stress with positive and with negative strain, as magnitudes.
    limits: [Real; 2],
}

impl ElasticPlastic {
    /// `positive` and `negative` are the magnitudes of the limits on each side; `None` has none.
    ///
    /// # Errors
    /// `ENG-E-0008` for nonfinite values; `ENG-E-0010` for `e` ≤ 0, a negative limit, or both
    /// zero.
    pub fn new(
        e: Real,
        positive_limit: Option<Real>,
        negative_limit: Option<Real>,
    ) -> EResult<Self> {
        positive(e, "E (Pa)")?;
        let limit = |value: Option<Real>| match value {
            None => Ok(Real::INFINITY),
            Some(value) => finite(value, "Limit (Pa)"),
        };
        let limits = [limit(positive_limit)?, limit(negative_limit)?];
        if limits.iter().any(|l| *l < 0.0) || limits == [0.0; 2] {
            return Err(EngineError::new(
                "ENG-E-0010",
                "The limits of elastic_plastic cannot be negative, nor both zero.",
            ));
        }
        Ok(Self { e, limits })
    }
}

impl UniaxialLaw for ElasticPlastic {
    fn kind(&self) -> &'static str {
        ELASTIC_PLASTIC.kind
    }

    fn contract(&self) -> ContractId {
        ELASTIC_PLASTIC.contract
    }

    fn state_len(&self) -> usize {
        1
    }

    fn initial_state(&self) -> Vec<Real> {
        vec![0.0]
    }

    fn initial_tangent(&self) -> Real {
        self.e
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
        vector(committed, 1, "Accepted history [ε_p]")?;
        finite(strain, "ε")?;
        trial.copy_from_slice(committed);
        let elastic = finite(self.e * (strain - committed[0]), "σ_tr (Pa)")?;
        let (sign, limit) = if elastic > 0.0 {
            (1.0, self.limits[0])
        } else {
            (-1.0, self.limits[1])
        };
        if elastic.abs() <= limit && limit > 0.0 {
            return Ok([elastic, self.e]);
        }
        if limit == 0.0 {
            // At rest the side that holds gives the stiffness.
            return Ok([0.0, if elastic == 0.0 { self.e } else { 0.0 }]);
        }
        trial[0] = finite(strain - sign * limit / self.e, "Trial ε_p")?;
        Ok([sign * limit, 0.0])
    }
}
