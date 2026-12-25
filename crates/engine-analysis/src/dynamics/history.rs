//! Response in time, whichever method found it.

use super::excitation::Excitation;
use super::invalid;
use super::modes::Elastic;
use crate::finite;
use crate::static_state::StaticState;
use crate::superposition::{accumulate, LoadedPattern, ModelParts, Responses, Superposition};
use engine_assembly::LinearSystem;
use engine_contracts::CaseRef;
use engine_core::{DofIndex, EResult, EngineError, EntityRef, NodeId, Real};
use engine_linalg::LinAlgBackend;
use std::sync::Arc;

/// Solution as a sum of static responses, each one with a coefficient in time.
///
/// [`Self::recover`] reads the forces of the whole model from it.
#[derive(Clone, Debug)]
pub struct DynamicHistory {
    pub(super) steps: usize,
    pub(super) time_step: Real,
    /// Parts of each step in the coefficients.
    pub(super) divisions: usize,
    pub(super) elastic: Vec<Elastic>,
    pub(super) elastic_series: Vec<Vec<Real>>,
    /// Sources whose loads act on the elements, in the order of their states.
    pub(super) loaded: Vec<Excitation>,
    pub(super) loaded_series: Vec<Vec<Real>>,
    pub(super) motion: Motion,
}

/// Velocities and accelerations of the nodes, at the steps.
#[derive(Clone, Debug)]
pub(super) enum Motion {
    /// Sum of global shapes.
    Shapes(Vec<Shape>),
    /// Some nodes, read while the solution advances: `[velocity, absolute acceleration]`.
    Observed(Vec<(NodeId, [Vec<[Real; 6]>; 2])>),
}

#[derive(Clone, Debug)]
pub(super) struct Shape {
    pub global: Vec<Real>,
    /// Empty for the ground, whose velocity is not known.
    pub velocities: Vec<Real>,
    pub accelerations: Vec<Real>,
}

impl DynamicHistory {
    /// Number of steps, including t = 0.
    pub fn steps(&self) -> usize {
        self.steps
    }

    /// Time between steps, s.
    pub fn time_step(&self) -> Real {
        self.time_step
    }

    /// Load cases that act, in the order in which [`Self::recover`] takes their states.
    pub fn cases(&self) -> Vec<CaseRef> {
        let case = |source: &Excitation| match source {
            Excitation::Case(case) => Some(case.clone()),
            Excitation::Ground(_) => None,
        };
        self.loaded.iter().filter_map(case).collect()
    }

    /// Response of every node, member, surface, and story in each step.
    ///
    /// `loads` has the static state of each of [`Self::cases`] with factor 1, and `state` is
    /// a constant one that adds to all the steps, such as gravity. Solve all of them in one
    /// call of [`StaticState::solve_with_check`], so that they have the same sections.
    ///
    /// # Errors
    ///
    /// ENG-E-0010 if there is not one state per case, or their sections differ; otherwise
    /// those of [`crate::results::CaseResults::recover`].
    pub fn recover<'a, B: LinAlgBackend>(
        &'a self,
        system: &LinearSystem<B>,
        model: ModelParts<'_>,
        loads: &[StaticState],
        state: Option<&StaticState>,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Superposition<'a>> {
        let responses = states(
            system,
            model,
            &self.elastic,
            &self.loaded,
            loads,
            state,
            check,
        )?;
        Ok(self.sum(responses))
    }

    pub(super) fn sum(&self, responses: Responses) -> Superposition<'_> {
        let series = self.elastic_series.iter().chain(&self.loaded_series);
        Superposition {
            responses: Arc::new(responses),
            coefficients: series.map(Vec::as_slice).collect(),
            steps: self.steps,
            divisions: self.divisions,
        }
    }

    /// Absolute accelerations of a node in each step, `[Ux, Uy, Uz, Rx, Ry, Rz]`, in m/s²
    /// and rad/s².
    ///
    /// By modes, the static part of the ones left out adds no acceleration.
    ///
    /// # Errors
    ///
    /// ENG-E-0003 if the node does not exist; ENG-E-0010 if a direct integration did not
    /// observe it.
    pub fn accelerations<B: LinAlgBackend>(
        &self,
        system: &LinearSystem<B>,
        node: NodeId,
    ) -> EResult<Vec<[Real; 6]>> {
        self.motion.read(system, node, self.steps, 1)
    }

    /// Velocities of a node relative to the ground in each step, in m/s and rad/s.
    ///
    /// # Errors
    ///
    /// Those of [`Self::accelerations`].
    pub fn velocities<B: LinAlgBackend>(
        &self,
        system: &LinearSystem<B>,
        node: NodeId,
    ) -> EResult<Vec<[Real; 6]>> {
        self.motion.read(system, node, self.steps, 0)
    }
}

/// Recovers the elastic patterns and joins the states of the loaded cases.
pub(super) fn states<B: LinAlgBackend>(
    system: &LinearSystem<B>,
    model: ModelParts<'_>,
    elastic: &[Elastic],
    loaded: &[Excitation],
    loads: &[StaticState],
    state: Option<&StaticState>,
    check: &mut dyn FnMut() -> EResult<()>,
) -> EResult<Responses> {
    if loads.len() != loaded.len() {
        return Err(invalid(
            "the recovery needs one static state per load case, in the order of `cases`.",
        ));
    }
    let read;
    let members = match loads.first().or(state) {
        Some(state) => {
            read = state.at_sections(model.members);
            &read
        }
        None => model.members,
    };
    let patterns = elastic.iter().map(|p| (&p.free[..], &p.force[..]));
    let loads: Vec<_> = loads.iter().map(LoadedPattern::of).collect();
    let state = state.map(LoadedPattern::of);
    let model = ModelParts { members, ..model };
    Responses::recover(system, patterns, &loads, state.as_ref(), model, check)
}

impl Motion {
    /// Velocity if `order` is 0, and acceleration if it is 1.
    fn read<B: LinAlgBackend>(
        &self,
        system: &LinearSystem<B>,
        node: NodeId,
        steps: usize,
        order: usize,
    ) -> EResult<Vec<[Real; 6]>> {
        system.dof_map().coordinates(node)?;
        let shapes = match self {
            Self::Observed(nodes) => {
                let found = nodes.iter().find(|(id, _)| *id == node);
                let mut error = invalid(
                    "the node was not observed; add it to `observed` before the integration.",
                );
                error.entities.push(EntityRef::Node(node));
                return found.map(|(_, m)| m[order].clone()).ok_or(error);
            }
            Self::Shapes(shapes) => shapes,
        };
        let series: Vec<_> = shapes
            .iter()
            .map(|s| {
                if order == 0 {
                    &s.velocities
                } else {
                    &s.accelerations
                }
            })
            .collect();
        let active: Vec<_> = (0..shapes.len())
            .filter(|&i| !series[i].is_empty())
            .collect();
        let series: Vec<_> = active.iter().map(|&i| &series[i][..]).collect();
        let mut result = vec![[0.0; 6]; steps];
        for (index, dof) in node_dofs(system, node)? {
            let shape: Vec<_> = active.iter().map(|&i| shapes[i].global[index]).collect();
            let mut values = vec![0.0; steps];
            accumulate(&mut values, 0, &shape, &series);
            finite(&values)?;
            for (row, value) in result.iter_mut().zip(values) {
                row[dof] = value;
            }
        }
        Ok(result)
    }
}

/// Global index and position in `[Ux, Uy, Uz, Rx, Ry, Rz]` of the components of a node.
pub(super) fn node_dofs<B: LinAlgBackend>(
    system: &LinearSystem<B>,
    node: NodeId,
) -> EResult<Vec<(usize, usize)>> {
    let map = system.dof_map();
    map.coordinates(node)?;
    let mut found = Vec::new();
    for index in 0..map.len() {
        let (id, dof) = map.label(DofIndex(index as u32))?;
        if id == node {
            found.push((index, dof.index()));
        }
    }
    Ok(found)
}

/// Motion of the structure at t = 0. By default it is at rest without deformation.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InitialMotion {
    /// Displacements of some nodes; the others do not move.
    pub displacements: Vec<(NodeId, engine_core::Dof, Real)>,
    /// Velocities of some nodes.
    pub velocities: Vec<(NodeId, engine_core::Dof, Real)>,
    /// Load cases that deform the structure until they are let go at t = 0, each one with its
    /// factor. They add to `displacements`.
    pub released: Vec<(CaseRef, Real)>,
}

impl InitialMotion {
    /// Free displacements and velocities.
    pub(super) fn free<B: LinAlgBackend>(
        &self,
        system: &mut LinearSystem<B>,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<[Vec<Real>; 2]> {
        let count = system.constraints().free_dofs().len();
        let read = |values: &[(NodeId, engine_core::Dof, Real)]| -> EResult<Vec<Real>> {
            let mut free = vec![0.0; count];
            for &(node, dof, value) in values {
                finite(&[value])?;
                let Some(index) = system.reduced_index(node, dof)? else {
                    let mut error: EngineError = invalid(
                        "an initial motion must be of a free component that is not tied to a diaphragm master.",
                    );
                    error.entities.push(EntityRef::Node(node));
                    return Err(error);
                };
                free[index.0 as usize] += value;
            }
            Ok(free)
        };
        let mut displacements = read(&self.displacements)?;
        let velocities = read(&self.velocities)?;
        if !self.released.is_empty() {
            for free in system.solve_cases_with_check(&self.released, check)? {
                for (sum, value) in displacements.iter_mut().zip(free) {
                    *sum += value;
                }
            }
        }
        finite(&displacements)?;
        Ok([displacements, velocities])
    }

    pub(super) fn is_rest(&self) -> bool {
        self.displacements.is_empty() && self.velocities.is_empty() && self.released.is_empty()
    }
}
