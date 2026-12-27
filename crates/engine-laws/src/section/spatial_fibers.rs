//! Section of a spatial bar made of fibers, with elastic torsion; contract `section/1`.
//!
//! Own derivation in `provenance/ENG-ELM-016.md`.

use crate::{finite, positive, vector, LawDescriptor};
use engine_contracts::{DMat, SectionLaw, SectionResponse, UniaxialLaw};
use engine_core::{ContractId, Dim, EResult, EngineError, Real};
use std::sync::Arc;

/// Spatial fiber section descriptor, method 0.1.0.
pub const SPATIAL_FIBER_SECTION: LawDescriptor = LawDescriptor {
    kind: "fiber_section.spatial",
    contract: ContractId::new("section", 1, 0),
    version: (0, 1, 0),
};

/// Area concentrated at a point of the section.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpatialFiber {
    /// Area, m².
    pub area: Real,
    /// Local y from the member axis, m.
    pub y: Real,
    /// Local z from the member axis, m.
    pub z: Real,
    /// Position of its law in the list of the section.
    pub law: usize,
}

/// Section in D3 with e = [ε0, κy, κz, θ′] and s = [N, My, Mz, T];
/// ε(y, z) = ε0 + κy z − κz y.
///
/// N = Σ σ A, My = Σ z σ A, and Mz = −Σ y σ A, with positive N in tension. Plane sections
/// remain plane, there is no slip, and torsion is elastic and apart: T = GJ θ′. The axes do
/// not have to be principal ones nor start at the centroid. History is that of the fibers.
///
/// ```
/// use engine_contracts::SectionLaw;
/// use engine_laws::section::{SpatialFiber, SpatialFiberSection};
/// use engine_laws::uniaxial::Elastic;
/// use std::sync::Arc;
/// let fiber = |y, z| SpatialFiber { area: 0.25, y, z, law: 0 };
/// let fibers = vec![fiber(-1.0, -2.0), fiber(1.0, -2.0), fiber(-1.0, 2.0), fiber(1.0, 2.0)];
/// let section = SpatialFiberSection::new(vec![Arc::new(Elastic::new(100.0)?)], fibers, 7.0)?;
/// let response = section.respond(&[0.0, 0.01, 0.02, 0.1], &[])?;
/// assert_eq!(response.resultants, vec![0.0, 4.0, 2.0, 0.7000000000000001]);
/// # Ok::<(), engine_core::EngineError>(())
/// ```
#[derive(Clone)]
pub struct SpatialFiberSection {
    laws: Vec<Arc<dyn UniaxialLaw>>,
    fibers: Arc<[SpatialFiber]>,
    /// Length of the history of each law.
    lengths: Vec<usize>,
    state_len: usize,
    torsion: Real,
    /// Ratio of [`Self::over_length`].
    stretch: Real,
}

/// `[N, My, Mz]` and their derivative with respect to `[ε0, κy, κz]`.
pub type Bending = ([Real; 3], [[Real; 3]; 3]);

impl SpatialFiberSection {
    /// `torsion` is GJ, N·m². ENG-E-0010 for no fibers, a nonpositive area or GJ, or a missing
    /// law; ENG-E-0008 for nonfinite values.
    pub fn new(
        laws: Vec<Arc<dyn UniaxialLaw>>,
        fibers: Vec<SpatialFiber>,
        torsion: Real,
    ) -> EResult<Self> {
        if fibers.is_empty() {
            return Err(EngineError::new("ENG-E-0010", "The section has no fibers."));
        }
        positive(torsion, "GJ (N·m²)")?;
        let lengths: Vec<_> = laws.iter().map(|law| law.state_len()).collect();
        let mut state_len = 0;
        for fiber in &fibers {
            positive(fiber.area, "Fiber area (m²)")?;
            finite(fiber.y, "Fiber y (m)")?;
            finite(fiber.z, "Fiber z (m)")?;
            state_len += lengths
                .get(fiber.law)
                .ok_or_else(|| EngineError::new("ENG-E-0010", "Fiber: missing law."))?;
        }
        Ok(Self {
            laws,
            fibers: fibers.into(),
            lengths,
            state_len,
            torsion,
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
    pub fn fibers(&self) -> &[SpatialFiber] {
        &self.fibers
    }

    /// GJ, N·m².
    pub fn torsion(&self) -> Real {
        self.torsion
    }

    /// [`SectionLaw::respond`] without torsion: `[N, My, Mz]` for `[ε0, κy, κz]`. It writes
    /// the trial history, of length `state_len`, in `trial`.
    pub fn bend(
        &self,
        [axial, about_y, about_z]: [Real; 3],
        committed: &[Real],
        trial: &mut [Real],
    ) -> EResult<Bending> {
        for history in [committed.len(), trial.len()] {
            if history != self.state_len {
                return Err(EngineError::new(
                    "ENG-E-0010",
                    format!(
                        "Section history: length {history}; expected {}.",
                        self.state_len
                    ),
                ));
            }
        }
        let mut sum = [0.0; 3];
        let mut stiffness = [[0.0; 3]; 3];
        let mut start = 0;
        for fiber in self.fibers.iter() {
            let end = start + self.lengths[fiber.law];
            let [stress, tangent] = self.laws[fiber.law].respond_into(
                axial + about_y * fiber.z - about_z * fiber.y,
                &committed[start..end],
                &mut trial[start..end],
            )?;
            start = end;
            let shape = [1.0, fiber.z, -fiber.y];
            let (force, rigidity) = (stress * fiber.area, tangent * fiber.area);
            for (i, row) in stiffness.iter_mut().enumerate() {
                sum[i] += force * shape[i];
                let left = rigidity * shape[i];
                for (value, right) in row.iter_mut().zip(&shape[..=i]) {
                    *value += left * right;
                }
            }
        }
        for (i, j) in [(0, 1), (0, 2), (1, 2)] {
            stiffness[i][j] = stiffness[j][i];
        }
        for value in sum.iter().chain(stiffness.as_flattened()) {
            finite(*value, "Section response")?;
        }
        Ok((sum, stiffness))
    }

    /// Those of `strain_range` on the laws as they were written, before [`Self::over_length`].
    pub fn written(&self, ranges: &[[Real; 2]]) -> Vec<[Real; 2]> {
        let laws = self.laws.iter().zip(ranges);
        laws.map(|(law, range)| range.map(|strain| law.written_strain(strain, self.stretch)))
            .collect()
    }

    /// Least and greatest strain of the fibers of each law for `[ε0, κy, κz]`; `[0, 0]` for an
    /// unused law.
    pub fn strain_range(&self, [axial, about_y, about_z]: [Real; 3]) -> Vec<[Real; 2]> {
        let mut out: Vec<Option<[Real; 2]>> = vec![None; self.laws.len()];
        for fiber in self.fibers.iter() {
            let strain = axial + about_y * fiber.z - about_z * fiber.y;
            let [low, high] = out[fiber.law].unwrap_or([strain; 2]);
            out[fiber.law] = Some([low.min(strain), high.max(strain)]);
        }
        out.into_iter().map(Option::unwrap_or_default).collect()
    }
}

impl SectionLaw for SpatialFiberSection {
    fn kind(&self) -> &'static str {
        SPATIAL_FIBER_SECTION.kind
    }

    fn contract(&self) -> ContractId {
        SPATIAL_FIBER_SECTION.contract
    }

    fn dim(&self) -> Dim {
        Dim::D3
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
        vector(e, 4, "Generalized deformations")?;
        let mut trial_state = vec![0.0; self.state_len];
        let (sum, k) = self.bend([e[0], e[1], e[2]], committed, &mut trial_state)?;
        let twist = finite(self.torsion * e[3], "T (N·m)")?;
        let row = |i: usize| [k[i][0], k[i][1], k[i][2], 0.0];
        let rows = [row(0), row(1), row(2), [0.0, 0.0, 0.0, self.torsion]];
        Ok(SectionResponse {
            resultants: vec![sum[0], sum[1], sum[2], twist],
            tangent: DMat::new(4, 4, rows.concat())?,
            trial_state,
        })
    }
}
