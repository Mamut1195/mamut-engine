//! Structure on springs with more forces on some patches of it, which an outside calculation
//! gives.
//!
//! A slab on layered ground is the case: the structure is solved on reference springs, the
//! ground is somewhere else, and both only share the mean settlement and the force of each
//! patch. [`Patches`] gives the settlements that the ground has to match, and recovers the
//! whole model once the forces are known. Derivation in `provenance/ENG-ELM-015.md`.
use crate::cuts::Cuts;
use crate::finite;
use crate::results::{CaseResults, MemberRecovery, SurfaceRecovery};
use engine_assembly::{Constraints, LinearSystem};
use engine_contracts::{CaseRef, SystemView};
use engine_core::{DofIndex, EResult, EngineError, Real};
use engine_linalg::{DMat, LinAlgBackend, SymFactorization};

/// Nodal forces that one unit on a patch leaves, by global index. The settlement of the patch
/// is the work of these forces: their product by the displacements.
pub type Share = Vec<(DofIndex, Real)>;

/// Patches of a structure, with its factor.
pub struct Patches {
    factor: Box<dyn SymFactorization>,
    constraints: Constraints,
    shares: Vec<Share>,
}

/// Loads that act together, and the displacements under them.
pub struct Loaded {
    nodal: Vec<Real>,
    force: Vec<Real>,
    free: Vec<Real>,
}

impl Patches {
    /// Factors the stiffness, with the springs that hold the structure for now.
    ///
    /// # Errors
    /// `ENG-E-0006` for a mechanism, with its node; `ENG-E-0008` for shares that are not
    /// finite; `ENG-E-0010` for an index that the system does not have.
    pub fn new<B: LinAlgBackend>(
        system: &mut LinearSystem<B>,
        shares: Vec<Share>,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Self> {
        for (index, value) in shares.iter().flatten() {
            finite(&[*value])?;
            system.dof_map().label(*index)?;
        }
        let stiffness = system.reduced_stiffness().clone();
        Ok(Self {
            factor: system.factorize_reduced_with_check(&stiffness, check)?,
            constraints: system.constraints().clone(),
            shares,
        })
    }

    /// Solves the cases of `terms` acting together, each one with its factor. Prescribed
    /// displacements enter once, without a factor.
    ///
    /// # Errors
    /// `ENG-E-0003` for a missing case, and `ENG-E-0008` for values that are not finite.
    pub fn load<B: LinAlgBackend>(
        &self,
        system: &LinearSystem<B>,
        terms: &[(CaseRef, Real)],
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Loaded> {
        let size = system.dof_map().len();
        let (mut nodal, mut force) = (vec![0.0; size], vec![0.0; size]);
        for (case, factor) in terms {
            add(&mut nodal, &system.global_nodal_force(case, *factor)?);
            add(&mut force, &system.global_force(case, *factor)?);
        }
        let mut loaded = Loaded {
            nodal,
            force,
            free: vec![0.0; system.n_free_dofs()],
        };
        self.solve(system, &mut loaded, check)?;
        Ok(loaded)
    }

    /// Displacements of the forces, with one correction that leaves only rounding.
    fn solve<B: LinAlgBackend>(
        &self,
        system: &LinearSystem<B>,
        loaded: &mut Loaded,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<()> {
        for _ in 0..2 {
            let internal = system.global_internal_force(&loaded.free)?;
            let force = loaded.force.iter().zip(&internal);
            let rest: Vec<Real> = force.map(|(f, k)| f - k).collect();
            let rest = self.constraints.project_force(&rest)?;
            add(&mut loaded.free, &self.displace(rest, check)?);
        }
        finite(&loaded.free)
    }

    fn displace(
        &self,
        force: Vec<Real>,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Vec<Real>> {
        let force = DMat::new(force.len(), 1, force)?;
        Ok(self
            .factor
            .solve_with_check(&force, check)?
            .values()
            .to_vec())
    }

    /// Settlement of each patch under some loads.
    ///
    /// # Errors
    /// `ENG-E-0008` for values that are not finite.
    pub fn settlements(&self, loaded: &Loaded) -> EResult<Vec<Real>> {
        let settled = self.read(&self.constraints.expand(&loaded.free)?);
        finite(&settled)?;
        Ok(settled)
    }

    fn read(&self, global: &[Real]) -> Vec<Real> {
        let read = |share: &Share| {
            let parts = share.iter().map(|(i, value)| value * global[i.0 as usize]);
            parts.sum()
        };
        self.shares.iter().map(read).collect()
    }

    /// Nodal forces of the forces on the patches.
    fn spread(&self, forces: &[Real], size: usize) -> EResult<Vec<Real>> {
        if forces.len() != self.shares.len() {
            return Err(EngineError::new(
                "ENG-E-0010",
                format!(
                    "Patches: {} forces for {} patches.",
                    forces.len(),
                    self.shares.len()
                ),
            ));
        }
        let mut nodal = vec![0.0; size];
        for (force, share) in forces.iter().zip(&self.shares) {
            for (i, value) in share {
                nodal[i.0 as usize] += force * value;
            }
        }
        Ok(nodal)
    }

    /// Settlement of each patch under forces on the patches alone.
    ///
    /// # Errors
    /// `ENG-E-0010` unless there is one force per patch; those of the factor.
    pub fn settle(
        &self,
        forces: &[Real],
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Vec<Real>> {
        let size = self.constraints.prescribed_values().len();
        let nodal = self
            .constraints
            .project_force(&self.spread(forces, size)?)?;
        let free = self.displace(nodal, check)?;
        // Without the prescribed displacements, which are of the loads.
        let mut global = self.constraints.expand(&free)?;
        let still = self.constraints.expand(&vec![0.0; free.len()])?;
        for (u, p) in global.iter_mut().zip(still) {
            *u -= p;
        }
        Ok(self.read(&global))
    }

    /// Everything under the loads and the `forces` on the patches. `members` and `surfaces`
    /// bring their loads already with the factors, and the surfaces of the patches also the
    /// force on them.
    ///
    /// # Errors
    /// Those of [`CaseResults::recover`]: the equilibrium of every node is checked.
    #[allow(clippy::too_many_arguments)]
    pub fn recover<B: LinAlgBackend>(
        &self,
        system: &LinearSystem<B>,
        case: CaseRef,
        mut loaded: Loaded,
        forces: &[Real],
        (members, surfaces): (&[MemberRecovery<'_>], &[SurfaceRecovery<'_>]),
        cuts: &Cuts,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<CaseResults> {
        let spread = self.spread(forces, loaded.force.len())?;
        add(&mut loaded.force, &spread);
        self.solve(system, &mut loaded, check)?;
        CaseResults::recover_force(
            case,
            system,
            &loaded.free,
            (&loaded.nodal, &loaded.force),
            members,
            surfaces,
            cuts,
            check,
        )
    }
}

fn add(sum: &mut [Real], values: &[Real]) {
    for (sum, value) in sum.iter_mut().zip(values) {
        *sum += value;
    }
}
