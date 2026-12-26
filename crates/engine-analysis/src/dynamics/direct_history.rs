//! `timeHistory.direct`: linear integration of the whole matrices, step by step.
//!
//! Every mode of the model responds, and the damping can be anywhere. The matrix
//! `M + (1+α)(γ h C + β h² K)` is factorized once, because the step does not change.
//!
//! [`StepRule`] says which method to use. All of them are stable with any step, but they
//! are not exact: the average acceleration lengthens a period T by `(π h/T)²/3`, so a mode
//! needs about 20 steps per period for 1 % of period error, and a mode shorter than some
//! steps is not integrated but still oscillates. HHT-α removes those.
//!
//! Between the points of a step the load is what the function says **at the points**: a jump
//! that is not in a step is seen in the next one.
//!
//! The forces of the members come from the displacements of all the steps, written as sums of
//! a few vectors ([`DirectHistoryResults::basis_size`]) with an error of
//! [`COMPRESSION`] in the norm of the strain energy.

use super::basis::{energy_norm, Basis, BLOCK};
use super::damping::{Elongation, StructuralDamping};
use super::excitation::{distinct, forces, Excitation, ExcitationHistory, Force, TimeFunction};
use super::grid::Grid;
use super::history::{node_dofs, DynamicHistory, InitialMotion, Motion};
use super::invalid;
use super::matrices::{combine, entries_of, is_zero, times, Matrices};
use super::modes::{dot, solve, Elastic};
use crate::finite;
use engine_assembly::LinearSystem;
use engine_contracts::MassKind;
use engine_core::{DofIndex, EResult, NodeId, Real};
use engine_linalg::{LinAlgBackend, SparseMatrix, SymMatrix, Triplet};
use std::ops::Deref;

/// Part of the greatest displacement, in the norm of the strain energy, that the forces of the
/// members can miss.
pub const COMPRESSION: Real = 1e-10;

/// Rule of integration.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StepRule {
    /// Newmark, `u' = u + h v + h² [(½ − β) a + β a']` and `v' = v + h [(1 − γ) a + γ a']`.
    ///
    /// β = 1/4 and γ = 1/2 is the average acceleration: second order, and it keeps the
    /// energy exactly. γ > 1/2 removes energy from every mode and is only of first order.
    Newmark {
        /// At least `(γ + ½)²/4`; smaller ones are unstable with long steps.
        beta: Real,
        /// At least 1/2; smaller ones add energy.
        gamma: Real,
    },
    /// Hilber, Hughes, and Taylor, with the equation of motion between both ends of the step,
    /// `β = (1 − α)²/4`, and `γ = ½ − α`. Second order; it damps the modes that the step
    /// cannot follow and almost not the others.
    HhtAlpha {
        /// From −1/3 to 0; zero is the average acceleration, and −0.05 to −0.1 is usual.
        alpha: Real,
    },
}

impl StepRule {
    /// The average acceleration of Newmark, without numerical damping.
    pub const AVERAGE_ACCELERATION: Self = Self::Newmark {
        beta: 0.25,
        gamma: 0.5,
    };

    /// `[α, β, γ]`.
    pub(super) fn parameters(self) -> EResult<[Real; 3]> {
        match self {
            Self::Newmark { beta, gamma } => {
                finite(&[beta, gamma])?;
                let needed = (gamma + 0.5) * (gamma + 0.5) / 4.0;
                if gamma < 0.5 || beta < needed * (1.0 - 1e-12) {
                    return Err(invalid(
                        "Newmark is stable with any step only if gamma ≥ 1/2 and beta ≥ (gamma + 1/2)²/4; use 1/2 and 1/4.",
                    ));
                }
                Ok([0.0, beta, gamma])
            }
            Self::HhtAlpha { alpha } => {
                finite(&[alpha])?;
                if !(-1.0 / 3.0..=0.0).contains(&alpha) {
                    return Err(invalid("the alpha of HHT goes from −1/3 to 0."));
                }
                let beta = (1.0 - alpha) * (1.0 - alpha) / 4.0;
                Ok([alpha, beta, 0.5 - alpha])
            }
        }
    }
}

/// Options without defaults.
#[derive(Clone, Debug)]
pub struct DirectHistoryOptions {
    /// Mass type.
    pub mass_kind: MassKind,
    /// Damping of the whole model.
    pub damping: StructuralDamping,
    /// Rule of integration.
    pub rule: StepRule,
    /// Time between the steps where the response is read, s.
    pub time_step: Real,
    /// Number of steps, including t = 0.
    pub steps: usize,
    /// Integration steps in each of them, at least one.
    pub substeps: usize,
    /// Nodes whose velocity and acceleration are kept.
    pub observed: Vec<NodeId>,
}

/// Work and energy from t = 0, J, relative to the ground.
///
/// `kinetic + strain + damped` is the initial energy plus `input`. The average acceleration
/// keeps it exactly; in the other methods, the difference is what the method removes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EnergyBalance {
    /// Of the mass.
    pub kinetic: Real,
    /// Of the deformation.
    pub strain: Real,
    /// Taken by the damping until now.
    pub damped: Real,
    /// Work of the excitation until now.
    pub input: Real,
}

/// Response in time by direct integration.
#[derive(Clone, Debug)]
pub struct DirectHistoryResults {
    history: DynamicHistory,
    /// Energy in each step.
    pub energy: Vec<EnergyBalance>,
    /// Force of each localized damper in each step, N, positive when it is in tension.
    pub damper_forces: Vec<Vec<Real>>,
    /// Number of vectors that the displacements of all the steps need.
    pub basis_size: usize,
}

impl Deref for DirectHistoryResults {
    type Target = DynamicHistory;

    fn deref(&self) -> &DynamicHistory {
        &self.history
    }
}

/// Linear direct integration.
pub struct DirectHistory;

impl DirectHistory {
    /// Public method identifier.
    pub const KIND: &'static str = "timeHistory.direct";

    /// Integrates from the initial motion.
    ///
    /// The components without mass start in equilibrium with the loads of the first instant,
    /// whatever `initial` says about them.
    ///
    /// # Errors
    ///
    /// ENG-E-0010 for an invalid option, damping, or function, or an imposed support
    /// displacement; ENG-E-0003 for a missing case or node; ENG-E-0008 for nonfinite values;
    /// otherwise the errors of the factorization.
    pub fn run_with_check<B: LinAlgBackend>(
        system: &mut LinearSystem<B>,
        excitations: &[ExcitationHistory<'_>],
        initial: &InitialMotion,
        options: &DirectHistoryOptions,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<DirectHistoryResults> {
        check()?;
        let [alpha, beta, gamma] = options.rule.parameters()?;
        if options.substeps == 0 {
            return Err(invalid("each step needs one integration step or more."));
        }
        let (sources, position) = distinct(excitations.iter().map(|e| &e.source));
        let sources_force = forces(system, options.mass_kind, &sources)?;
        // The points of the functions are not steps here: they are read at the steps.
        let mut grid = Grid::new(options.steps, options.time_step, std::iter::empty())?;
        grid.divide(options.substeps);
        let mut samples: Vec<Vec<Real>> = vec![vec![0.0; grid.records()]; sources.len()];
        let h = options.time_step / options.substeps as Real;
        for (e, k) in excitations.iter().zip(&position) {
            finite(&[e.scale, e.delay])?;
            for (i, value) in samples[*k].iter_mut().enumerate() {
                *value += e.scale * read(e.function, i as Real * h - e.delay, h);
            }
        }
        let matrices = Matrices::of(system, options.mass_kind)?;
        let constraints = system.constraints();
        let map = system.dof_map();
        let dampers = options.damping.dashpots.iter();
        let dampers = dampers
            .map(|d| d.elongation(map, constraints))
            .collect::<EResult<Vec<Elongation>>>()?;
        let damping = &options.damping;
        let viscous = matrices.damping(constraints, damping.rayleigh, &damping.blocks, &dampers)?;
        let reduced = sources_force
            .iter()
            .map(|f| constraints.project_force(&f.global))
            .collect::<EResult<Vec<_>>>()?;
        let load = |i: usize| {
            let mut sum = vec![0.0; matrices.mass.rows()];
            for (force, series) in reduced.iter().zip(&samples) {
                if series[i] != 0.0 {
                    for (sum, f) in sum.iter_mut().zip(force) {
                        *sum += series[i] * f;
                    }
                }
            }
            sum
        };
        let observed = observe(system, &options.observed, &sources_force)?;
        let mut first_load = load(0);
        let [mut u, mut v] = initial.free(system, check)?;
        let mut a = start(
            system,
            &matrices,
            &viscous,
            &first_load,
            [&mut u, &mut v],
            check,
        )?;

        let implicit = (1.0 + alpha) * h;
        let effective = combine(&[
            (1.0, &matrices.mass),
            (implicit * gamma, &viscous),
            (implicit * beta * h, &matrices.stiffness),
        ])?;
        let factor =
            system.factorize_reduced_with_check(&SymMatrix::from_lower(effective)?, check)?;
        // Static response to each source: the rest of the displacement is elastic.
        let stiffness = system.factorize_free()?;
        let statics = solve(stiffness.as_ref(), &reduced, check)?;
        drop(stiffness);

        let mut basis = Basis::default();
        let mut largest: Real = 0.0;
        let mut coefficients: Vec<Vec<Real>> = Vec::with_capacity(options.steps);
        let mut block = Vec::with_capacity(BLOCK);
        let mut energy = Vec::with_capacity(options.steps);
        let mut total = EnergyBalance::default();
        let mut damper_forces = vec![Vec::with_capacity(options.steps); dampers.len()];
        let mut motion: Vec<_> = observed
            .iter()
            .map(|o| (o.node, [Vec::new(), Vec::new()]))
            .collect();
        let mut internal = times(&matrices.stiffness, &u)?;
        let mut resisted = times(&viscous, &v)?;
        for i in 0..grid.records() {
            if i > 0 {
                check()?;
                let next_load = load(i);
                let ahead: Vec<_> = (0..u.len())
                    .map(|k| u[k] + h * v[k] + h * h * (0.5 - beta) * a[k])
                    .collect();
                let faster: Vec<_> = (0..v.len())
                    .map(|k| v[k] + h * (1.0 - gamma) * a[k])
                    .collect();
                let elastic = times(&matrices.stiffness, &ahead)?;
                let slow = times(&viscous, &faster)?;
                let rhs: Vec<_> = (0..u.len())
                    .map(|k| {
                        (1.0 + alpha) * (next_load[k] - slow[k] - elastic[k])
                            - alpha * (first_load[k] - resisted[k] - internal[k])
                    })
                    .collect();
                let next = solve(factor.as_ref(), &[rhs], check)?.swap_remove(0);
                let before = (u, v);
                u = ahead;
                v = faster;
                for k in 0..u.len() {
                    u[k] += beta * h * h * next[k];
                    v[k] += gamma * h * next[k];
                }
                a = next;
                internal = times(&matrices.stiffness, &u)?;
                let now = times(&viscous, &v)?;
                for k in 0..u.len() {
                    let moved = u[k] - before.0[k];
                    total.input += moved * (first_load[k] + next_load[k]) / 2.0;
                    total.damped += moved * (resisted[k] + now[k]) / 2.0;
                }
                resisted = now;
                first_load = next_load;
            }
            if i % options.substeps != 0 {
                continue;
            }
            total.kinetic = dot(&v, &times(&matrices.mass, &v)?) / 2.0;
            total.strain = dot(&u, &internal) / 2.0;
            finite(&[total.kinetic, total.strain, total.damped, total.input])?;
            energy.push(total);
            largest = largest.max(energy_norm(&u, &internal));
            let mut rest = u.clone();
            for (known, series) in statics.iter().zip(&samples) {
                if series[i] != 0.0 {
                    for (rest, known) in rest.iter_mut().zip(known) {
                        *rest -= series[i] * known;
                    }
                }
            }
            block.push((rest, COMPRESSION * largest));
            if block.len() == BLOCK {
                coefficients.extend(basis.add_block(&matrices.stiffness, &block)?);
                block.clear();
            }
            for (forces, damper) in damper_forces.iter_mut().zip(&dampers) {
                forces.push(damper.coefficient * damper.of(&v));
            }
            for (o, (_, [velocities, accelerations])) in observed.iter().zip(&mut motion) {
                velocities.push(o.read(&v));
                let mut absolute = o.read(&a);
                for (ground, series) in o.ground.iter().zip(&samples) {
                    for (sum, g) in absolute.iter_mut().zip(ground) {
                        *sum += g * series[i];
                    }
                }
                accelerations.push(absolute);
            }
        }
        coefficients.extend(basis.add_block(&matrices.stiffness, &block)?);
        let coefficients = basis.compress(&mut coefficients, COMPRESSION);
        let mut history = DynamicHistory {
            steps: options.steps,
            time_step: options.time_step,
            divisions: 1,
            elastic: basis.patterns(system)?,
            elastic_series: (0..basis.len())
                .map(|b| coefficients.iter().map(|c| c[b]).collect())
                .collect(),
            loaded: Vec::new(),
            loaded_series: Vec::new(),
            motion: Motion::Observed(motion),
        };
        let parts = sources
            .into_iter()
            .zip(sources_force)
            .zip(statics)
            .zip(samples);
        for (((source, force), free), series) in parts {
            let series = series.into_iter().step_by(options.substeps).collect();
            if matches!(source, Excitation::Case(_)) {
                history.loaded.push(source);
                history.loaded_series.push(series);
            } else {
                let force = force.global;
                history.elastic.push(Elastic { free, force });
                history.elastic_series.push(series);
            }
        }
        Ok(DirectHistoryResults {
            history,
            energy,
            damper_forces,
            basis_size: basis.len(),
        })
    }
}

/// Value of a function at an instant: after a jump, and the last value at its end.
pub(super) fn read(function: &TimeFunction, t: Real, h: Real) -> Real {
    let points = function.points();
    let [first, last] = [points[0], points[points.len() - 1]];
    let near = 1e-9 * h;
    if t < first[0] - near || t > last[0] + near {
        return 0.0;
    }
    if t >= last[0] - near {
        return last[1];
    }
    // An interval that starts here and is shorter than any segment that matters.
    let from = t.max(first[0]);
    let snapped = points.iter().rev().find(|p| (p[0] - t).abs() <= near);
    snapped.map_or_else(|| function.across([from, from])[0], |p| p[1])
}

/// Components of a node over the free displacements.
pub(super) struct Observer {
    pub node: NodeId,
    pub rows: Vec<(usize, Vec<(DofIndex, Real)>)>,
    /// By source: the motion of the node with a unit acceleration of the ground.
    pub ground: Vec<[Real; 6]>,
}

impl Observer {
    pub fn read(&self, free: &[Real]) -> [Real; 6] {
        let mut result = [0.0; 6];
        for (dof, row) in &self.rows {
            result[*dof] = row.iter().map(|(i, c)| c * free[i.0 as usize]).sum();
        }
        result
    }
}

pub(super) fn observe<B: LinAlgBackend>(
    system: &LinearSystem<B>,
    nodes: &[NodeId],
    forces: &[Force],
) -> EResult<Vec<Observer>> {
    let mut result = Vec::with_capacity(nodes.len());
    for &node in nodes {
        let dofs = node_dofs(system, node)?;
        let mut rows = Vec::with_capacity(dofs.len());
        for &(index, dof) in &dofs {
            let row = system
                .constraints()
                .free_transformation_row(DofIndex(index as u32))?;
            rows.push((dof, row.to_vec()));
        }
        let ground = forces.iter().map(|force| {
            let mut motion = [0.0; 6];
            for &(index, dof) in &dofs {
                motion[dof] = force.ground.as_ref().map_or(0.0, |g| g[index]);
            }
            motion
        });
        result.push(Observer {
            node,
            rows,
            ground: ground.collect(),
        });
    }
    Ok(result)
}

/// Acceleration at t = 0. The components without mass take the position, velocity, and
/// acceleration of a static response to the others.
pub(super) fn start<B: LinAlgBackend>(
    system: &mut LinearSystem<B>,
    matrices: &Matrices,
    viscous: &SparseMatrix,
    load: &[Real],
    [u, v]: [&mut Vec<Real>; 2],
    check: &mut dyn FnMut() -> EResult<()>,
) -> EResult<Vec<Real>> {
    let n = load.len();
    let mut massive = vec![false; n];
    for row in 0..n {
        for (col, value) in entries_of(&matrices.mass, row) {
            if value != 0.0 {
                massive[row] = true;
                massive[col] = true;
            }
        }
    }
    let keeps = !massive.contains(&false);
    // Keeps the rows of one kind and puts ones in the diagonal of the others.
    let part = |matrix: &SparseMatrix, kind: bool| {
        let mut entries = Vec::new();
        for row in 0..n {
            if massive[row] == kind {
                let own = entries_of(matrix, row).filter(|(col, _)| massive[*col] == kind);
                entries.extend(own.map(|(col, value)| Triplet { row, col, value }));
            } else {
                entries.push(Triplet {
                    row,
                    col: row,
                    value: 1.0,
                });
            }
        }
        SymMatrix::from_lower(SparseMatrix::from_triplets(n, n, &entries)?)
    };
    // Static response of the components without mass to those that have it, and to a load.
    let follow = if keeps {
        None
    } else {
        Some(system.factorize_reduced_with_check(&part(&matrices.stiffness, false)?, check)?)
    };
    let mut settle = |values: &mut Vec<Real>, load: Option<&[Real]>| -> EResult<()> {
        let Some(factor) = &follow else { return Ok(()) };
        let mut rhs: Vec<_> = (0..n)
            .map(|k| if massive[k] { values[k] } else { 0.0 })
            .collect();
        let pull = times(&matrices.stiffness, &rhs)?;
        for k in (0..n).filter(|&k| !massive[k]) {
            rhs[k] = load.map_or(0.0, |f| f[k]) - pull[k];
        }
        *values = solve(factor.as_ref(), &[rhs], check)?.swap_remove(0);
        Ok(())
    };
    settle(u, Some(load))?;
    settle(v, None)?;
    let internal = times(&matrices.stiffness, u)?;
    let resisted = times(viscous, v)?;
    let rhs: Vec<_> = (0..n)
        .map(|k| {
            let balance = load[k] - internal[k] - resisted[k];
            if massive[k] {
                balance
            } else {
                0.0
            }
        })
        .collect();
    if rhs.iter().all(|r| *r == 0.0) || is_zero(&matrices.mass) {
        return Ok(vec![0.0; n]);
    }
    let factor = system.factorize_reduced(&part(&matrices.mass, true)?)?;
    let mut a = solve(factor.as_ref(), &[rhs], &mut || Ok(()))?.swap_remove(0);
    settle(&mut a, None)?;
    Ok(a)
}
