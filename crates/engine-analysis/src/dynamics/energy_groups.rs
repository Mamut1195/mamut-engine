//! Energy of some parts of the structure in [`super::nonlinear_history`].
//!
//! The work of the elements and that of the damping are sums over the elements and the dampers,
//! so each group has its own terms of the same sums, with the same mean of the forces in each
//! accepted step. What is linear does not need them: with a symmetric K the sum of
//! `Δuᵀ(K u + K u')/2` is the change of `½ uᵀ K u`, which is read only at the instants.
//! Derivation in `provenance/ENG-ANL-017.md`.

use super::damping::DampingBlock;
use super::invalid;
use super::matrices::times;
use super::modes::dot;
use super::nonlinear_history::{power, Motion, State};
use crate::finite;
use crate::newton::Act;
use engine_assembly::LinearSystem;
use engine_core::{EResult, Real};
use engine_linalg::LinAlgBackend;

/// Parts of the structure whose energy is counted together.
#[derive(Clone, Debug, Default)]
pub struct EnergyGroup {
    /// Positions of its elements among the variable ones of the system.
    pub elements: Vec<usize>,
    /// Stiffness of its linear elements.
    pub stiffness: Vec<DampingBlock>,
    /// Its part of [`super::damping::StructuralDamping::blocks`].
    pub damping: Vec<DampingBlock>,
    /// Positions of its dampers: the linear ones, and then the others.
    pub dampers: Vec<usize>,
}

/// Energy of a group in each instant from t = 0, J.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GroupEnergy {
    /// Work of its elements, recoverable or not.
    pub work: Vec<Real>,
    /// Work of its dampers and of its damping.
    pub damped: Vec<Real>,
}

/// Sums of the accepted steps.
pub(super) struct Ledger<'a> {
    groups: &'a [EnergyGroup],
    /// The variable elements at the end of the last step.
    acts: Vec<Act>,
    /// Of each group: work of its variable elements, and of its damping.
    sums: Vec<[Real; 2]>,
    hinges: Real,
    /// Energy of the linear elements of each group at the start.
    start: Vec<Real>,
    found: Vec<GroupEnergy>,
    hinge_energy: Vec<Real>,
}

impl<'a> Ledger<'a> {
    /// From the accepted displacements of `system`.
    pub fn new<B: LinAlgBackend>(
        groups: &'a [EnergyGroup],
        acts: Vec<Act>,
        dampers: usize,
        system: &LinearSystem<B>,
    ) -> EResult<Self> {
        let missing = |group: &EnergyGroup| {
            group.elements.iter().any(|i| *i >= acts.len())
                || group.dampers.iter().any(|i| *i >= dampers)
        };
        if groups.iter().any(missing) {
            return Err(invalid(
                "a group of energy names an element or a damper that does not exist.",
            ));
        }
        Ok(Self {
            start: stored(groups, system.accepted_displacement(), system)?,
            groups,
            acts,
            sums: vec![[0.0; 2]; groups.len()],
            hinges: 0.0,
            found: vec![GroupEnergy::default(); groups.len()],
            hinge_energy: Vec::new(),
        })
    }

    /// One accepted step, with the work of the hinges of each variable element.
    pub fn add(
        &mut self,
        motion: &Motion,
        [from, to]: [&State; 2],
        acts: Vec<Act>,
        hinges: &[[Real; 2]],
    ) -> EResult<()> {
        let moved: Vec<_> = to.u.iter().zip(&from.u).map(|(b, a)| b - a).collect();
        let speed = to.v.iter().zip(&from.v).map(|(b, a)| (a + b) / 2.0);
        let speed: Vec<_> = speed.collect();
        let parts = self.groups.iter().zip(&motion.groups).zip(&mut self.sums);
        for ((group, viscous), [work, damped]) in parts {
            for &i in &group.elements {
                let (a, b) = (&self.acts[i], &acts[i]);
                for k in 0..a.u.len() {
                    *work += (b.u[k] - a.u[k]) * (a.force[k] + b.force[k]) / 2.0;
                }
                // What the damping gives the hinges is work of the element.
                *work += hinges[i][1];
                *damped -= hinges[i][1];
                for act in [a, b] {
                    for (k, force) in act.damping.iter().enumerate() {
                        *damped += (b.u[k] - a.u[k]) * force / 2.0;
                    }
                }
            }
            if let Some(viscous) = viscous {
                *damped += dot(&moved, &times(viscous, &speed)?);
            }
            for &i in &group.dampers {
                let (exponent, damper) = &motion.dampers[i];
                let pull = |v: &[Real]| power(damper.coefficient, *exponent, damper.of(v))[0];
                *damped += damper.of(&moved) * (pull(&from.v) + pull(&to.v)) / 2.0;
            }
            finite(&[*work, *damped])?;
        }
        self.hinges += hinges.iter().map(|[all, _]| all).sum::<Real>();
        self.acts = acts;
        finite(&[self.hinges])
    }

    /// One instant, with the free displacements of the structure.
    pub fn read<B: LinAlgBackend>(
        &mut self,
        free: &[Real],
        system: &LinearSystem<B>,
    ) -> EResult<()> {
        let now = stored(self.groups, free, system)?;
        for (k, found) in self.found.iter_mut().enumerate() {
            let [work, damped] = self.sums[k];
            found.work.push(work + now[k] - self.start[k]);
            found.damped.push(damped);
        }
        self.hinge_energy.push(self.hinges);
        Ok(())
    }

    pub fn finish(self) -> (Vec<GroupEnergy>, Vec<Real>) {
        (self.found, self.hinge_energy)
    }
}

/// Energy of the linear elements of each group.
fn stored<B: LinAlgBackend>(
    groups: &[EnergyGroup],
    free: &[Real],
    system: &LinearSystem<B>,
) -> EResult<Vec<Real>> {
    let global = system.constraints().expand(free)?;
    let energy = groups.iter().map(|group| {
        let blocks = group.stiffness.iter().map(|block| {
            let u = block.location.iter().map(|i| global[i.0 as usize]);
            let u: Vec<_> = u.collect();
            let rows = block.matrix.values().chunks_exact(u.len().max(1));
            rows.zip(&u)
                .map(|(row, u_i)| u_i * dot(row, &u))
                .sum::<Real>()
                / 2.0
        });
        blocks.sum()
    });
    let energy: Vec<_> = energy.collect();
    finite(&energy)?;
    Ok(energy)
}
