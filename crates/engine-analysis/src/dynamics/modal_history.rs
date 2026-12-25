//! `timeHistory.modalForces`: forces and ground motion in time, by modes.
//!
//! Each mode is `q̈ + 2 ζ ω q̇ + ω² q = φᵀ F(t)`. The functions are straight between their
//! points, and each part is integrated in closed form, also when their points do not agree
//! with the steps: the step only says where the response is read.
//!
//! The modes left out follow the load statically. Written with whole static responses,
//! `u = Σ_k s_k(t) K⁻¹ F_k + Σ_j (φ_j/ω_j²) (ω_j² q_j − φ_jᵀ F(t))`: the first sum has the
//! loads of the members, and the second one is the dynamic part of the modes.
//!
//! An initial motion is represented only by the modes requested:
//! [`ModalHistoryResults::initial_energy`] says how much of it.

use super::damping::ModalDamping;
use super::excitation::{distinct, forces, Excitation, ExcitationHistory, Force};
use super::grid::{Grid, Sampled};
use super::history::{DynamicHistory, InitialMotion, Motion, Shape};
use super::invalid;
use super::modes::{dot, elastic, ModeOptions, Modes};
use crate::finite;
use crate::oscillator::Propagator;
use crate::patterns::multiply;
use crate::superposition::accumulate;
use crate::time_history::POINTS_PER_PERIOD;
use engine_assembly::LinearSystem;
use engine_core::math;
use engine_core::{EResult, Real};
use engine_linalg::LinAlgBackend;
use std::f64::consts::TAU;
use std::ops::Deref;

// As in `time_history`: a mode much shorter than the step follows the load.
const MAX_DIVISIONS: usize = 20;
const MAX_COEFFICIENTS: usize = 1 << 25;

/// Options without defaults.
#[derive(Clone, Debug)]
pub struct ModalHistoryOptions {
    /// Modes that respond dynamically.
    pub modes: ModeOptions,
    /// Damping of each mode; the ratios may pass one.
    pub damping: ModalDamping,
    /// Time between the steps where the response is read, s.
    pub time_step: Real,
    /// Number of steps, including t = 0.
    pub steps: usize,
}

/// Response in time by modes.
#[derive(Clone, Debug)]
pub struct ModalHistoryResults {
    pub(super) history: DynamicHistory,
    /// Periods of the modes, in descending order, s.
    pub periods: Vec<Real>,
    /// Damping ratio of each mode.
    pub damping: Vec<Real>,
    /// Parts of the initial strain and kinetic energy that the modes represent; `None` for
    /// one that is zero.
    pub initial_energy: [Option<Real>; 2],
    /// For each excitation that is a motion of the ground, share of the free mass that the
    /// modes represent.
    pub mass_fractions: Vec<Option<Real>>,
}

impl Deref for ModalHistoryResults {
    type Target = DynamicHistory;

    fn deref(&self) -> &DynamicHistory {
        &self.history
    }
}

/// Linear response by modes.
pub struct ModalHistory;

impl ModalHistory {
    /// Public method identifier.
    pub const KIND: &'static str = "timeHistory.modalForces";

    /// Solves the modes, the static responses, and the coefficients in time.
    ///
    /// Without `excitations` the structure vibrates freely from its initial motion.
    ///
    /// # Errors
    ///
    /// ENG-E-0010 for an invalid option, an imposed support displacement, or a mode without
    /// stiffness; ENG-E-0003 for a missing case or node; ENG-E-0008 for nonfinite values;
    /// otherwise the errors of the modes and of the factorization.
    pub fn run_with_check<B: LinAlgBackend>(
        system: &mut LinearSystem<B>,
        excitations: &[ExcitationHistory<'_>],
        initial: &InitialMotion,
        options: &ModalHistoryOptions,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<ModalHistoryResults> {
        check()?;
        let (sources, position) = distinct(excitations.iter().map(|e| &e.source));
        let all = forces(system, options.modes.mass_kind, &sources)?;
        let functions = |k: usize| {
            let terms = excitations.iter().zip(&position);
            terms
                .filter(move |(_, p)| **p == k)
                .map(|(e, _)| (e.function, e.scale, e.delay))
        };
        let breaks = excitations.iter().flat_map(|e| {
            let points = e.function.points().iter();
            points.map(|p| p[0] + e.delay)
        });
        let mut grid = Grid::new(options.steps, options.time_step, breaks)?;
        let mut core = solve(
            system,
            &all,
            initial,
            options.modes,
            &options.damping,
            check,
        )?;
        core.divide(&mut grid);
        let represented = |k: &usize| {
            let mass = all[*k].ground_mass.filter(|m| *m > 0.0)?;
            let factors = core.projections.iter().map(|row| row[*k]);
            Some(factors.map(|p| p * p).sum::<Real>() / mass)
        };
        let mass_fractions = position.iter().map(represented).collect();
        let mut samples = Vec::with_capacity(sources.len());
        for k in 0..sources.len() {
            samples.push(grid.sample(functions(k))?);
        }
        core.integrate(&grid, &samples, check)?;
        let mut results = core.finish(system, sources, all, samples, &grid, check)?;
        results.mass_fractions = mass_fractions;
        Ok(results)
    }
}

/// Modes with their loads, before and after the integration.
#[derive(Clone, Debug)]
pub(super) struct Core {
    modes: Modes,
    ratios: Vec<Real>,
    projections: Vec<Vec<Real>>,
    initial: Vec<[Real; 2]>,
    energy: [Option<Real>; 2],
    /// `ω² q − φᵀ F`, in the divisions of the steps.
    dynamic: Vec<Vec<Real>>,
    velocities: Vec<Vec<Real>>,
    accelerations: Vec<Vec<Real>>,
}

/// Solves the modes and projects the loads.
pub(super) fn solve<B: LinAlgBackend>(
    system: &mut LinearSystem<B>,
    forces: &[Force],
    initial: &InitialMotion,
    options: ModeOptions,
    damping: &ModalDamping,
    check: &mut dyn FnMut() -> EResult<()>,
) -> EResult<Core> {
    let modes = Modes::solve(system, options, check)?;
    let ratios = damping.ratios(options.count, &modes.eigenvalues)?;
    let projections = modes.project(forces)?;
    let mut start = vec![[0.0; 2]; modes.len()];
    let mut energy = [None; 2];
    if !initial.is_rest() {
        let motion = initial.free(system, check)?;
        for (order, free) in motion.iter().enumerate() {
            let global = system.constraints().expand(free)?;
            let matrix = if order == 0 {
                system.stiffness()
            } else {
                system.global_mass(options.mass_kind)
            };
            let total = dot(&global, &multiply(matrix, &global)?);
            let mut represented = 0.0;
            for (j, state) in start.iter_mut().enumerate() {
                state[order] = dot(&modes.inertia[j], &global);
                let weight = if order == 0 {
                    modes.eigenvalues[j]
                } else {
                    1.0
                };
                represented += weight * state[order] * state[order];
            }
            finite(&[total, represented])?;
            energy[order] = (total > 0.0).then(|| represented / total);
        }
    }
    Ok(Core {
        modes,
        ratios,
        projections,
        initial: start,
        energy,
        dynamic: Vec::new(),
        velocities: Vec::new(),
        accelerations: Vec::new(),
    })
}

impl Core {
    /// Periods of the modes, in descending order, s.
    pub fn periods(&self) -> Vec<Real> {
        let eigenvalues = self.modes.eigenvalues.iter();
        eigenvalues.map(|&v| TAU / math::sqrt(v)).collect()
    }

    /// Global inertia force `M φ` of each mode.
    pub fn inertia(&self) -> &[Vec<Real>] {
        &self.modes.inertia
    }

    /// Divides the steps so that the shortest mode is well read.
    pub fn divide(&self, grid: &mut Grid) {
        let eigenvalues = self.modes.eigenvalues.iter();
        let shortest = eigenvalues.fold(0.0, |a: Real, &b| a.max(b));
        let points = POINTS_PER_PERIOD * grid.step * math::sqrt(shortest) / TAU;
        let columns = self.modes.len() + self.projections.first().map_or(0, Vec::len);
        let limit = (MAX_COEFFICIENTS / columns / grid.steps).max(1);
        grid.divide((points.min(MAX_DIVISIONS as Real).ceil() as usize).clamp(1, limit));
    }

    /// Integrates every mode. `samples` has one item per force.
    pub fn integrate(
        &mut self,
        grid: &Grid,
        samples: &[Sampled],
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<()> {
        let [starts, ends, records] = [0, 1, 2].map(|which| {
            let series = samples.iter().map(|s| match which {
                0 => &s.start[..],
                1 => &s.end[..],
                _ => &s.recorded[..],
            });
            series.collect::<Vec<_>>()
        });
        for (j, &eigenvalue) in self.modes.eigenvalues.iter().enumerate() {
            check()?;
            let project = |series: &[&[Real]], count: usize| {
                let mut sum = vec![0.0; count];
                accumulate(&mut sum, 0, &self.projections[j], series);
                sum
            };
            let start = project(&starts, grid.intervals.len());
            let end = project(&ends, grid.intervals.len());
            let force = project(&records, grid.records());
            let zeta = self.ratios[j];
            let resistance = 2.0 * zeta * math::sqrt(eigenvalue);
            let widths = grid.widths.iter();
            let across: Vec<_> = widths
                .map(|&h| Propagator::new(eigenvalue, zeta, h))
                .collect();
            let mut state = self.initial[j];
            let mut dynamic = Vec::with_capacity(grid.records());
            let mut velocities = Vec::with_capacity(grid.steps);
            let mut accelerations = Vec::with_capacity(grid.steps);
            let mut record = |state: [Real; 2]| {
                let i = dynamic.len();
                let elastic = eigenvalue * state[0] - force[i];
                dynamic.push(elastic);
                if i % grid.divisions == 0 {
                    velocities.push(state[1]);
                    accelerations.push(-elastic - resistance * state[1]);
                }
            };
            record(state);
            for event in &grid.events {
                let (a, b) = (start[event.interval], end[event.interval]);
                let p = [event.from, event.to].map(|x| a * (1.0 - x) + b * x);
                let slope = (p[1] - p[0]) / grid.widths[event.width];
                state = across[event.width].advance(state, p, slope);
                if event.recorded {
                    record(state);
                }
            }
            finite(&dynamic)?;
            finite(&accelerations)?;
            self.dynamic.push(dynamic);
            self.velocities.push(velocities);
            self.accelerations.push(accelerations);
        }
        Ok(())
    }

    /// Joins the modes and the static responses of the sources.
    pub fn finish<B: LinAlgBackend>(
        mut self,
        system: &mut LinearSystem<B>,
        sources: Vec<Excitation>,
        forces: Vec<Force>,
        samples: Vec<Sampled>,
        grid: &Grid,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<ModalHistoryResults> {
        let mut patterns = std::mem::take(&mut self.modes.inertia);
        let mut results = self.join(grid);
        let history = &mut results.history;
        let Motion::Shapes(shapes) = &mut history.motion else {
            return Err(invalid("the modes have no shapes."));
        };
        for (k, (force, sample)) in forces.into_iter().zip(samples).enumerate() {
            if let Some(global) = force.ground {
                let steps = sample.recorded.iter().step_by(grid.divisions);
                shapes.push(Shape {
                    global,
                    velocities: Vec::new(),
                    accelerations: steps.copied().collect(),
                });
                patterns.push(force.global);
                history.elastic_series.push(sample.recorded);
            } else {
                history.loaded.extend(sources.get(k).cloned());
                history.loaded_series.push(sample.recorded);
            }
        }
        check()?;
        let factor = system.factorize_free()?;
        history.elastic = elastic(system, factor.as_ref(), patterns, check)?;
        Ok(results)
    }

    /// The motion of the modes, without the static responses.
    pub fn join(self, grid: &Grid) -> ModalHistoryResults {
        let periods = self.periods();
        let motion = self.modes.shapes.into_iter().zip(self.velocities);
        let shapes = motion.zip(self.accelerations);
        let shapes = shapes.map(|((global, velocities), accelerations)| Shape {
            global,
            velocities,
            accelerations,
        });
        ModalHistoryResults {
            history: DynamicHistory {
                steps: grid.steps,
                time_step: grid.step,
                divisions: grid.divisions,
                elastic: Vec::new(),
                elastic_series: self.dynamic,
                loaded: Vec::new(),
                loaded_series: Vec::new(),
                motion: Motion::Shapes(shapes.collect()),
            },
            periods,
            damping: self.ratios,
            initial_energy: self.energy,
            mass_fractions: Vec::new(),
        }
    }
}
