//! P-Delta of a load combination: every load acts at once, on its own axial forces.
//!
//! It solves `(K + Kg(u)) u = Σ γ F`, where Kg takes the axial forces of that same solution.
//! [`crate::pdelta`] keeps the ones of a gravity case instead, so it misses the axial force
//! that the lateral loads add to the columns. Second-order results cannot be superposed:
//! each combination needs its own solution. Axes and materials do not change, so rotations
//! must be small.
//!
//! Each correction solves the residual with a factor of `K + Kg` from a previous
//! approximation. The factor is renewed when Kg moves away from it, and its LDLᵀ inertia
//! says whether the structure is stable. See `provenance/ENG-ANL-013.md`.

use crate::pdelta::{multiply, reduce, sum, PDeltaOutcome, PDeltaTotal};
use crate::{finite, results::SecondOrderState};
use engine_assembly::LinearSystem;
use engine_contracts::{CaseRef, SystemView};
use engine_core::math;
use engine_core::{EResult, EngineError, Real};
use engine_linalg::{DMat, LinAlgBackend, SparseMatrix, SymFactorization};

/// Greatest change of Kg, relative to its greatest term, that keeps a factor.
const STALE: Real = 0.01;
/// Corrections with the final Kg, which leave only roundoff in the nodal equilibrium.
const FINAL_CORRECTIONS: usize = 20;
const ROUNDOFF: Real = 1e-13;

/// Settings of the iteration, without default values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CombinationOptions {
    /// Greatest [`CombinationSolution::correction`] that ends the iteration, in (0, 1).
    pub tolerance: Real,
    /// Maximum number of corrections after the linear solution; positive.
    pub max_iterations: usize,
}

/// Solution of one combination.
#[derive(Clone, Debug, PartialEq)]
pub struct CombinationSolution {
    /// Name of the combination.
    pub case: CaseRef,
    /// Load cases and their factors.
    pub terms: Vec<(CaseRef, Real)>,
    /// Termination of the analysis.
    pub outcome: PDeltaOutcome,
    /// Corrections after the linear solution.
    pub iterations: usize,
    /// Last correction in the energy norm, relative to the solution. It has no units, so
    /// displacements and rotations need no scales.
    pub correction: Real,
    /// Inertia (positive, negative, zero) of the last factor of `K + Kg`.
    pub inertia: (usize, usize, usize),
    /// 2×2 blocks used for inertia; None if the backend does not report this.
    pub inertia_uses_2x2: Option<bool>,
    /// Global displacements whose axial forces form Kg, m/rad.
    pub reference: Vec<Real>,
    /// Displacements and reactions, only with [`PDeltaOutcome::Completed`].
    pub total: Option<PDeltaTotal>,
}

impl CombinationSolution {
    /// The solution as recovery takes it; `None` unless it is complete.
    pub fn state(&self) -> Option<SecondOrderState<'_>> {
        self.total.as_ref().map(|total| SecondOrderState {
            case: self.case.clone(),
            terms: self.terms.clone(),
            reference: &self.reference,
            total,
        })
    }
}

/// P-Delta of the combinations of one system, which share the factor of K.
pub struct PDeltaCombinations {
    elastic: Box<dyn SymFactorization>,
    options: CombinationOptions,
}

impl PDeltaCombinations {
    /// Factors K. ENG-E-0010: invalid settings; ENG-E-0006: mechanism with node/DOF.
    pub fn new<B: LinAlgBackend>(
        system: &mut LinearSystem<B>,
        options: CombinationOptions,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Self> {
        finite(&[options.tolerance])?;
        if options.tolerance <= 0.0 || options.tolerance >= 1.0 || options.max_iterations == 0 {
            return Err(EngineError::new("ENG-E-0010", "P-Delta: invalid settings."));
        }
        let elastic = system.reduced_stiffness().clone();
        Ok(Self {
            elastic: system.factorize_reduced_with_check(&elastic, check)?,
            options,
        })
    }

    /// Solves the cases of `terms` acting together, each one with its factor.
    ///
    /// The geometric producers of the system must hold the span loads of this combination.
    /// Prescribed displacements of the system enter once, without a factor, and those of
    /// [`LinearSystem::set_settlements`] with the factor of their case. The system stays settled
    /// with these terms, so that the results can be read; [`LinearSystem::settle`] undoes it.
    /// ENG-E-0003: missing case; ENG-E-0006: `K + Kg` is singular; ENG-E-0008: nonfinite
    /// values; ENG-E-0010: no terms; ENG-E-0013: backend without inertia. An unstable
    /// or slow combination is an outcome, not an error. The system keeps its state.
    pub fn solve<B: LinAlgBackend>(
        &self,
        system: &mut LinearSystem<B>,
        case: CaseRef,
        terms: Vec<(CaseRef, Real)>,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<CombinationSolution> {
        check()?;
        if terms.is_empty() {
            return Err(EngineError::new("ENG-E-0010", "P-Delta: no load cases."));
        }
        let mut force = vec![0.0; system.dof_map().len()];
        for (case, factor) in &terms {
            for (sum, value) in force.iter_mut().zip(system.global_force(case, *factor)?) {
                *sum += value;
            }
        }
        finite(&force)?;
        system.settle(&terms)?;
        let mut u = vec![0.0; system.n_free_dofs()];
        let stiffness = system.stiffness().clone();
        correct(system, &stiffness, &*self.elastic, &force, &mut u, check)?;
        system.set_link_load(force.clone())?;
        let mut kg = system.geometric_at(&u)?;
        let mut matrix = sum(&stiffness, &kg)?;
        let mut solution = CombinationSolution {
            case,
            terms,
            outcome: PDeltaOutcome::NotConverged,
            iterations: 0,
            correction: Real::MAX,
            inertia: (0, 0, 0),
            inertia_uses_2x2: None,
            reference: Vec::new(),
            total: None,
        };
        loop {
            let factor =
                system.factorize_reduced_with_check(&reduce(system, &matrix)?, &mut *check)?;
            solution.inertia_uses_2x2 = factor.uses_2x2_pivots();
            solution.inertia = factor.info().inertia.ok_or_else(|| {
                EngineError::new("ENG-E-0013", "P-Delta: backend does not provide inertia.")
            })?;
            let (_, negative_eigenvalues, zero) = solution.inertia;
            if zero != 0 {
                return Err(EngineError::new(
                    "ENG-E-0006",
                    "P-Delta: rigidez total singular.",
                ));
            }
            if negative_eigenvalues > 0 {
                solution.outcome = PDeltaOutcome::Unstable {
                    negative_eigenvalues,
                };
                return Ok(solution);
            }
            let factored = kg.clone();
            while solution.correction > self.options.tolerance {
                if solution.iterations == self.options.max_iterations {
                    return Ok(solution);
                }
                solution.correction = correct(system, &matrix, &*factor, &force, &mut u, check)?;
                solution.iterations += 1;
                kg = system.geometric_at(&u)?;
                matrix = sum(&stiffness, &kg)?;
                if change(&kg, &factored) > STALE {
                    break;
                }
            }
            if change(&kg, &factored) > STALE {
                continue;
            }
            solution.reference = system.constraints().expand(&u)?;
            let mut last = Real::MAX;
            for _ in 0..FINAL_CORRECTIONS {
                let next = correct(system, &matrix, &*factor, &force, &mut u, check)?;
                if next <= ROUNDOFF || next > 0.5 * last {
                    break;
                }
                last = next;
            }
            solution.total = Some(PDeltaTotal {
                global_displacements: system.constraints().expand(&u)?,
                reactions: system.reactions_of(&matrix, &u, &force)?,
                diaphragms: system.diaphragm_forces_of(&matrix, &u, &force)?,
                ties: system.tie_forces_of(&matrix, &u, &force, true)?,
            });
            solution.outcome = PDeltaOutcome::Completed;
            return Ok(solution);
        }
    }
}

/// Adds to `u` the solution of its residual with `factor`, and returns the energy of that
/// correction over the one of the result, as the square root.
fn correct<B: LinAlgBackend>(
    system: &LinearSystem<B>,
    matrix: &SparseMatrix,
    factor: &dyn SymFactorization,
    force: &[Real],
    u: &mut [Real],
    check: &mut dyn FnMut() -> EResult<()>,
) -> EResult<Real> {
    let global = system.constraints().expand(u)?;
    let internal = multiply(matrix, &global)?;
    let residual: Vec<_> = force.iter().zip(&internal).map(|(f, k)| f - k).collect();
    let residual = system.constraints().project_force(&residual)?;
    let step = factor.solve_with_check(&DMat::new(u.len(), 1, residual.clone())?, check)?;
    if step.rows() != u.len() || step.cols() != 1 {
        return Err(EngineError::new(
            "ENG-E-0012",
            "P-Delta: invalid solution size.",
        ));
    }
    for (u, du) in u.iter_mut().zip(step.values()) {
        *u += du;
    }
    finite(u)?;
    let work = dot(step.values(), &residual).abs();
    let global = system.constraints().expand(u)?;
    let energy = dot(&global, &multiply(matrix, &global)?);
    finite(&[work, energy])?;
    Ok(if work == 0.0 {
        0.0
    } else if energy > 0.0 {
        math::sqrt(work / energy)
    } else {
        Real::MAX
    })
}

fn dot(a: &[Real], b: &[Real]) -> Real {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

/// Greatest difference between two geometric stiffnesses, over the greatest term of `kg`.
fn change(kg: &SparseMatrix, factored: &SparseMatrix) -> Real {
    if kg.values().len() != factored.values().len() {
        return Real::MAX;
    }
    let mut difference: Real = 0.0;
    let mut greatest: Real = 0.0;
    for (a, b) in kg.values().iter().zip(factored.values()) {
        difference = difference.max((a - b).abs());
        greatest = greatest.max(a.abs());
    }
    if difference == 0.0 {
        0.0
    } else {
        difference / greatest
    }
}
