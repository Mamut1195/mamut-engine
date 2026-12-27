//! Plane section made of fibers, each with its own uniaxial law; contract `section/1`.
//!
//! Own derivation in `provenance/ENG-SEC-003.md`.

use crate::{finite, positive, vector, LawDescriptor};
use engine_contracts::{DMat, SectionLaw, SectionResponse, UniaxialLaw};
use engine_core::{ContractId, Dim, EResult, EngineError, Real};
use std::sync::Arc;

/// Fiber section descriptor, method 0.1.0.
pub const FIBER_SECTION: LawDescriptor = LawDescriptor {
    kind: "fiber_section",
    contract: ContractId::new("section", 1, 0),
    version: (0, 1, 0),
};

/// Area concentrated at a point of the section.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fiber {
    /// Area, m².
    pub area: Real,
    /// Local y from the member axis, m.
    pub y: Real,
    /// Position of its law in the list of the section.
    pub law: usize,
}

/// Section in D2 with e = [ε0, κz] and s = [N, Mz]; ε(y) = ε0 − κz y.
///
/// N = Σ σ A and Mz = −Σ y σ A, with positive N in tension. Plane sections remain plane and
/// there is no slip between fibers. History is that of the fibers, in their order. The
/// member axis is y = 0, wherever the centroid is.
///
/// ```
/// use engine_contracts::SectionLaw;
/// use engine_laws::section::{Fiber, FiberSection};
/// use engine_laws::uniaxial::Elastic;
/// use std::sync::Arc;
/// let fibers = vec![Fiber { area: 0.5, y: -1.0, law: 0 }, Fiber { area: 0.5, y: 1.0, law: 0 }];
/// let section = FiberSection::new(vec![Arc::new(Elastic::new(200.0)?)], fibers)?;
/// assert_eq!(section.respond(&[0.01, 0.02], &[])?.resultants, vec![2.0, 4.0]);
/// # Ok::<(), engine_core::EngineError>(())
/// ```
#[derive(Clone)]
pub struct FiberSection {
    laws: Vec<Arc<dyn UniaxialLaw>>,
    fibers: Arc<[Fiber]>,
    state_len: usize,
    /// Ratio of [`Self::over_length`].
    stretch: Real,
}

impl FiberSection {
    /// ENG-E-0010 for no fibers, a nonpositive area, or a missing law; ENG-E-0008 for
    /// nonfinite values.
    pub fn new(laws: Vec<Arc<dyn UniaxialLaw>>, fibers: Vec<Fiber>) -> EResult<Self> {
        if fibers.is_empty() {
            return Err(EngineError::new("ENG-E-0010", "The section has no fibers."));
        }
        let mut state_len = 0;
        for fiber in &fibers {
            positive(fiber.area, "Fiber area (m²)")?;
            finite(fiber.y, "Fiber y (m)")?;
            let law = laws
                .get(fiber.law)
                .ok_or_else(|| EngineError::new("ENG-E-0010", "Fiber: missing law."))?;
            state_len += law.state_len();
        }
        Ok(Self {
            laws,
            fibers: fibers.into(),
            state_len,
            stretch: 1.0,
        })
    }

    /// The section with its laws [`UniaxialLaw::over_length`]; it shares the fibers.
    pub fn over_length(&self, ratio: Real) -> EResult<Self> {
        let law = |law: &Arc<dyn UniaxialLaw>| -> EResult<Arc<dyn UniaxialLaw>> {
            Ok(law.over_length(ratio)?.unwrap_or_else(|| law.clone()))
        };
        Ok(Self {
            laws: self.laws.iter().map(law).collect::<EResult<_>>()?,
            stretch: self.stretch * ratio,
            ..self.clone()
        })
    }

    /// Fibers in history order.
    pub fn fibers(&self) -> &[Fiber] {
        &self.fibers
    }

    /// Those of `strain_range` on the laws as they were written, before [`Self::over_length`].
    pub fn written(&self, ranges: &[[Real; 2]]) -> Vec<[Real; 2]> {
        let laws = self.laws.iter().zip(ranges);
        laws.map(|(law, range)| range.map(|strain| law.written_strain(strain, self.stretch)))
            .collect()
    }

    /// Least and greatest strain of the fibers of each law; `[0, 0]` for an unused law.
    pub fn strain_range(&self, axial_strain: Real, curvature: Real) -> Vec<[Real; 2]> {
        let mut out: Vec<Option<[Real; 2]>> = vec![None; self.laws.len()];
        for fiber in self.fibers.iter() {
            let strain = axial_strain - curvature * fiber.y;
            let [low, high] = out[fiber.law].unwrap_or([strain; 2]);
            out[fiber.law] = Some([low.min(strain), high.max(strain)]);
        }
        out.into_iter().map(Option::unwrap_or_default).collect()
    }
}

impl SectionLaw for FiberSection {
    fn kind(&self) -> &'static str {
        FIBER_SECTION.kind
    }

    fn contract(&self) -> ContractId {
        FIBER_SECTION.contract
    }

    fn dim(&self) -> Dim {
        Dim::D2
    }

    fn state_len(&self) -> usize {
        self.state_len
    }

    fn initial_state(&self) -> Vec<Real> {
        self.fibers
            .iter()
            .flat_map(|fiber| self.laws[fiber.law].initial_state())
            .collect()
    }

    fn respond(&self, e: &[Real], committed: &[Real]) -> EResult<SectionResponse> {
        vector(e, 2, "Generalized deformations")?;
        vector(committed, self.state_len, "Accepted history")?;
        let mut trial_state = Vec::with_capacity(self.state_len);
        let (mut n, mut m, mut ea, mut es, mut ei) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for fiber in self.fibers.iter() {
            let law = &self.laws[fiber.law];
            let start = trial_state.len();
            let history = &committed[start..start + law.state_len()];
            let response = law.respond(e[0] - e[1] * fiber.y, history)?;
            if response.trial_state.len() != history.len() {
                return Err(EngineError::new(
                    "ENG-E-0012",
                    "Fiber history changed its length.",
                ));
            }
            trial_state.extend_from_slice(&response.trial_state);
            let force = response.stress * fiber.area;
            let stiffness = response.tangent * fiber.area;
            n += force;
            m -= force * fiber.y;
            ea += stiffness;
            es -= stiffness * fiber.y;
            ei += stiffness * fiber.y * fiber.y;
        }
        for value in [n, m, ea, es, ei] {
            finite(value, "Section resultant")?;
        }
        Ok(SectionResponse {
            resultants: vec![n, m],
            tangent: DMat::new(2, 2, vec![ea, es, es, ei])?,
            trial_state,
        })
    }
}
