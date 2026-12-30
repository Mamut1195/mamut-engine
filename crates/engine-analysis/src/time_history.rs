//! `timeHistory.modal`: linear response to recorded ground accelerations.
//!
//! The displacements relative to the ground follow `M ü + C u̇ + K u = −M r a(t)`,
//! starting at rest. Each mode is a damped oscillator with
//! `q̈ + 2 ζ ω q̇ + ω² q = −P(t)` and `P = Σ_d Γ_d a_d`. The record is linear between
//! points, and each interval is integrated in closed form: there is no numerical
//! damping, period error, or stability limit. For the peaks, each interval is divided until
//! the shortest mode has [`POINTS_PER_PERIOD`] points.
//!
//! The modes left out respond statically: `u = Σ_j φ_j q_j − Σ_d g_d a_d`, where
//! `K g_d = M (r_d − Σ_j Γ_jd φ_j)` is the response to the mass outside the modes.
//! Forces are elastic, `K u`: they balance inertia and damping together.
//!
//! A [`StaticState`], such as gravity, adds to the response in every instant.
//!
//! As in [`crate::spectrum`], the mass at supports does not excite the structure or
//! enter its base shear.

use crate::cuts::Cuts;
use crate::finite;
use crate::oscillator::Propagator;
use crate::patterns::multiply;
use crate::results::{MemberRecovery, SurfaceRecovery};
use crate::static_state::StaticState;
use crate::superposition::{accumulate, LoadedPattern, ModelParts, Responses, Superposition};
use engine_assembly::LinearSystem;
use engine_contracts::MassKind;
use engine_core::math;
use engine_core::{DofIndex, EResult, EngineError, NodeId, Real};
use engine_linalg::{DMat, LinAlgBackend, ModeCount};
use engine_loads::mass::rigid_translation;
use std::sync::Arc;

/// Points in the period of the shortest mode when looking for peaks: between two of them an
/// oscillation can exceed the value read by 1 − cos(π/40) = 0.3 %.
pub const POINTS_PER_PERIOD: Real = 40.0;
// A mode much shorter than the step follows the record: its own oscillation is small.
const MAX_DIVISIONS: usize = 20;
// Limit on the memory of the divided coefficients.
const MAX_COEFFICIENTS: usize = 1 << 25;

fn invalid(message: &str) -> EngineError {
    EngineError::new("ENG-E-0010", format!("Time history: {message}"))
}

/// Ground acceleration along one direction, m/s², at equal time steps from t = 0.
#[derive(Clone, Copy, Debug)]
pub struct GroundMotion<'a> {
    /// Global direction, normalized by the analysis.
    pub direction: [Real; 3],
    /// Record; every motion has the same number of points.
    pub accelerations: &'a [Real],
}

/// Options without defaults.
#[derive(Clone, Copy, Debug)]
pub struct TimeHistoryOptions {
    /// Number of modes that respond dynamically; the equals of the last one are added.
    pub mode_count: usize,
    /// Mass type.
    pub mass_kind: MassKind,
    /// Damping ratio of every mode, in `[0, 1)`.
    pub damping: Real,
    /// Time between points of the records, s.
    pub time_step: Real,
}

/// Linear modal time history.
pub struct TimeHistory;

/// Solution as a sum of static responses, each one with a coefficient in time.
#[derive(Clone, Debug)]
pub struct TimeHistoryResults {
    /// Number of points, including t = 0.
    pub steps: usize,
    /// Periods of the modes, in descending order, s.
    pub periods: Vec<Real>,
    /// For each motion, share of the free mass that the modes represent.
    pub modal_mass_fractions: Vec<Option<Real>>,
    /// Divisions of each interval in the coefficients of `patterns`.
    divisions: usize,
    motions: Vec<[Real; 3]>,
    /// `Γ_jd` of each mode: one value per motion.
    participation: Vec<Vec<Real>>,
    patterns: Vec<Pattern>,
    shapes: Vec<Shape>,
}

#[derive(Clone, Debug)]
struct Pattern {
    free: Vec<Real>,
    force: Vec<Real>,
    coefficients: Vec<Real>,
}

/// Global vector whose sum with these accelerations is the absolute acceleration.
#[derive(Clone, Debug)]
struct Shape {
    global: Vec<Real>,
    accelerations: Vec<Real>,
}

/// What the displacement of a node, `[Ux, Uy, Uz]`, is made of:
/// `u(t) = constant + Σ_d (Σ_j modes_dj D_jd(t) − rest_d a_d(t))`, where
/// `D̈ + 2 ζ ω_j Ḋ + ω_j² D = −a_d(t)` from rest.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeParts {
    /// For each motion and mode, `Γ_jd φ_j`.
    pub modes: Vec<Vec<[Real; 3]>>,
    /// For each motion, static displacement of the mass outside the modes under a unit
    /// acceleration, s².
    pub rest: Vec<[Real; 3]>,
    /// Displacement of the static state, m.
    pub constant: [Real; 3],
}

impl TimeHistory {
    /// Public method identifier.
    pub const KIND: &'static str = "timeHistory.modal";

    /// Solves the modes, the static patterns, and the coefficients in time.
    ///
    /// `check` can stop the analysis with its own error.
    ///
    /// # Errors
    ///
    /// ENG-E-0010 for empty or different records, an invalid option, an imposed support
    /// displacement, or a mode without stiffness; ENG-E-0008 for nonfinite values;
    /// otherwise the errors of the modes and of the factorization.
    pub fn run_with_check<B: LinAlgBackend>(
        system: &mut LinearSystem<B>,
        motions: &[GroundMotion<'_>],
        options: &TimeHistoryOptions,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<TimeHistoryResults> {
        check()?;
        let steps = motions.first().map_or(0, |m| m.accelerations.len());
        if steps == 0 || motions.iter().any(|m| m.accelerations.len() != steps) {
            return Err(invalid("the motions need the same number of points."));
        }
        for motion in motions {
            finite(motion.accelerations)?;
        }
        finite(&[options.damping, options.time_step])?;
        if options.mode_count == 0
            || options.time_step <= 0.0
            || !(0.0..1.0).contains(&options.damping)
        {
            return Err(invalid(
                "at least one mode, a positive time step, and damping in [0, 1) are required.",
            ));
        }
        let prescribed = system.constraints().prescribed_values();
        if prescribed.iter().flatten().any(|v| *v != 0.0) {
            return Err(invalid(
                "the model has imposed displacements; solve them in a static case.",
            ));
        }
        let wanted = ModeCount::WithEquals(options.mode_count);
        let spectrum = system.lowest_modes_with_check(options.mass_kind, wanted, check)?;
        let count = spectrum.eigenvalues.len();
        if spectrum.rigid_mode_count > 0 || spectrum.eigenvalues.iter().any(|&v| v <= 0.0) {
            return Err(invalid("a mode has no stiffness."));
        }
        let mass = system.global_mass(options.mass_kind);
        // Without imposed displacements, `expand` is linear.
        let constraints = system.constraints();
        let mut directions = Vec::with_capacity(motions.len());
        let mut translations = Vec::with_capacity(motions.len());
        for motion in motions {
            let translation = rigid_translation(system.dof_map(), motion.direction)?;
            let free: Vec<_> = constraints
                .free_dofs()
                .iter()
                .map(|i| translation[i.0 as usize])
                .collect();
            let relative = constraints.expand(&free)?;
            let force = multiply(mass, &relative)?;
            directions.push((dot(&relative, &force)?, force));
            translations.push(translation);
        }
        let columns = count + motions.len();
        let shortest = spectrum
            .eigenvalues
            .iter()
            .fold(0.0, |a: Real, &b| a.max(b));
        let points =
            POINTS_PER_PERIOD * options.time_step * math::sqrt(shortest) / std::f64::consts::TAU;
        let divisions = (points.min(MAX_DIVISIONS as Real).ceil() as usize)
            .min(MAX_COEFFICIENTS / columns / steps)
            .max(1);
        let mut represented = vec![0.0; motions.len()];
        let mut remaining: Vec<_> = directions.iter().map(|(_, force)| force.clone()).collect();
        let mut participation = Vec::with_capacity(count);
        let mut patterns = Vec::with_capacity(count + motions.len());
        let mut shapes = Vec::with_capacity(count + motions.len());
        for (mode, &eigenvalue) in spectrum.eigenvalues.iter().enumerate() {
            check()?;
            let free: Vec<_> = spectrum
                .vectors
                .values()
                .iter()
                .skip(mode)
                .step_by(count)
                .copied()
                .collect();
            let global = constraints.expand(&free)?;
            let force = multiply(mass, &global)?;
            let mut load = vec![0.0; steps];
            let mut factors = Vec::with_capacity(motions.len());
            for (((motion, (_, inertia)), left), total) in motions
                .iter()
                .zip(&directions)
                .zip(&mut remaining)
                .zip(&mut represented)
            {
                let factor = dot(&global, inertia)?;
                for (left, f) in left.iter_mut().zip(&force) {
                    *left -= factor * f;
                }
                *total += factor * factor;
                factors.push(factor);
                for (value, a) in load.iter_mut().zip(motion.accelerations) {
                    *value += factor * a;
                }
            }
            participation.push(factors);
            let step = options.time_step;
            let motion = oscillator(eigenvalue, options.damping, step, divisions, &load);
            finite(&motion.accelerations)?;
            finite(&motion.elastic)?;
            patterns.push(Pattern {
                free: vec![],
                force,
                coefficients: motion.elastic,
            });
            shapes.push(Shape {
                global,
                accelerations: motion.accelerations,
            });
        }
        let modal_mass_fractions = represented
            .iter()
            .zip(&directions)
            .map(|(sum, (total, _))| (*total > 0.0).then(|| sum / total))
            .collect();
        for ((motion, force), global) in motions.iter().zip(remaining).zip(translations) {
            patterns.push(Pattern {
                free: vec![],
                force,
                coefficients: divide(motion.accelerations, divisions),
            });
            shapes.push(Shape {
                global,
                accelerations: motion.accelerations.to_vec(),
            });
        }
        let (rows, columns) = (constraints.free_dofs().len(), patterns.len());
        let mut loads = vec![0.0; rows * columns];
        for (column, pattern) in patterns.iter().enumerate() {
            let reduced = constraints.project_force(&pattern.force)?;
            for (row, value) in reduced.into_iter().enumerate() {
                loads[row * columns + column] = value;
            }
        }
        check()?;
        let loads = DMat::new(rows, columns, loads)?;
        let solved = system.factorize_free()?.solve_with_check(&loads, check)?;
        for (column, pattern) in patterns.iter_mut().enumerate() {
            let values = solved.values().iter().skip(column);
            pattern.free = values.step_by(columns).copied().collect();
        }
        Ok(TimeHistoryResults {
            steps,
            periods: spectrum
                .eigenvalues
                .iter()
                .map(|&v| std::f64::consts::TAU / math::sqrt(v))
                .collect(),
            modal_mass_fractions,
            divisions,
            motions: motions.iter().map(|m| m.direction).collect(),
            participation,
            patterns,
            shapes,
        })
    }
}

/// The record with the opposite sign and its linear intermediate values.
fn divide(record: &[Real], divisions: usize) -> Vec<Real> {
    let mut result = Vec::with_capacity(record.len() * divisions);
    result.extend(record.first().map(|a| -a));
    for pair in record.windows(2) {
        for k in 1..divisions {
            let part = k as Real / divisions as Real;
            result.push(-(pair[0] + (pair[1] - pair[0]) * part));
        }
        result.push(-pair[1]);
    }
    result
}

struct Motion {
    /// ω² q, with the divisions of each step.
    elastic: Vec<Real>,
    /// q̈ at the record points.
    accelerations: Vec<Real>,
}

/// `q̈ + 2 ζ ω q̇ + ω² q = −p` from rest, with p linear in each step.
///
/// Each part of a step is exact: see [`Propagator`].
fn oscillator(
    eigenvalue: Real,
    damping: Real,
    step: Real,
    divisions: usize,
    load: &[Real],
) -> Motion {
    let omega = math::sqrt(eigenvalue);
    let part = step / divisions as Real;
    let across = Propagator::new(eigenvalue, damping, part);
    let mut state = [0.0; 2];
    let mut result = Motion {
        elastic: Vec::with_capacity(load.len() * divisions),
        accelerations: Vec::with_capacity(load.len()),
    };
    for (i, &p) in load.iter().enumerate() {
        if i > 0 {
            let (first, last) = (-load[i - 1], -p);
            let slope = (last - first) / step;
            for k in 1..=divisions {
                let start = first + slope * part * (k - 1) as Real;
                let end = if k == divisions {
                    last
                } else {
                    first + slope * part * k as Real
                };
                state = across.advance(state, [start, end], slope);
                result.elastic.push(eigenvalue * state[0]);
            }
        } else {
            result.elastic.push(0.0);
        }
        let [q, velocity] = state;
        result
            .accelerations
            .push(-p - 2.0 * damping * omega * velocity - eigenvalue * q);
    }
    result
}

fn dot(a: &[Real], b: &[Real]) -> EResult<Real> {
    let sum = a.iter().zip(b).map(|(a, b)| a * b).sum();
    finite(&[sum])?;
    Ok(sum)
}

impl TimeHistoryResults {
    /// Response of every node, member, surface, and story to each static pattern, plus `state`.
    ///
    /// `members` and `surfaces` have no loads: those of `state` are already in it.
    ///
    /// # Errors
    ///
    /// Those of [`crate::results::CaseResults::recover`].
    pub fn recover<'a, B: LinAlgBackend>(
        &'a self,
        system: &LinearSystem<B>,
        members: &[MemberRecovery<'_>],
        surfaces: &[SurfaceRecovery<'_>],
        cuts: &Cuts,
        state: Option<&StaticState>,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Recovery<'a>> {
        let read;
        let members = match state {
            Some(state) => {
                read = state.at_sections(members);
                &read
            }
            None => members,
        };
        let patterns = self.patterns.iter().map(|p| (&p.free[..], &p.force[..]));
        let model = ModelParts {
            members,
            surfaces,
            cuts,
        };
        let state = state.map(LoadedPattern::of);
        let responses = Responses::recover(system, patterns, &[], state.as_ref(), model, check)?;
        Ok(Recovery {
            sum: Superposition {
                responses: Arc::new(responses),
                coefficients: self.patterns.iter().map(|p| &p.coefficients[..]).collect(),
                steps: self.steps,
                divisions: self.divisions,
            },
            results: self,
        })
    }

    /// Absolute accelerations of a node in each step, `[Ux, Uy, Uz, Rx, Ry, Rz]`, in m/s²
    /// and rad/s².
    ///
    /// The mass outside the modes moves with the ground: it adds no acceleration to it.
    ///
    /// # Errors
    ///
    /// ENG-E-0003 if the node does not exist.
    pub fn accelerations<B: LinAlgBackend>(
        &self,
        system: &LinearSystem<B>,
        node: NodeId,
    ) -> EResult<Vec<[Real; 6]>> {
        let map = system.dof_map();
        map.coordinates(node)?;
        let series: Vec<_> = self
            .shapes
            .iter()
            .map(|s| s.accelerations.as_slice())
            .collect();
        let mut result = vec![[0.0; 6]; self.steps];
        for index in 0..map.len() {
            let (id, dof) = map.label(DofIndex(index as u32))?;
            if id != node {
                continue;
            }
            let shape: Vec<_> = self.shapes.iter().map(|s| s.global[index]).collect();
            let mut values = vec![0.0; self.steps];
            accumulate(&mut values, 0, &shape, &series);
            finite(&values)?;
            for (row, value) in result.iter_mut().zip(values) {
                row[dof.index()] = value;
            }
        }
        Ok(result)
    }
}

/// Responses of the whole model at any instant. All of them include the static state.
///
/// In a step they are in equilibrium with the inertia and damping of that instant.
#[derive(Clone, Debug)]
pub struct Recovery<'a> {
    sum: Superposition<'a>,
    results: &'a TimeHistoryResults,
}

impl<'a> std::ops::Deref for Recovery<'a> {
    type Target = Superposition<'a>;

    fn deref(&self) -> &Self::Target {
        &self.sum
    }
}

impl Recovery<'_> {
    /// Names of the cases that [`Superposition::extremes`] returns.
    pub const NAMES: [&'static str; 2] = Superposition::NAMES;

    /// For each motion, the step with the greatest base shear along it, without the static
    /// state.
    ///
    /// # Errors
    ///
    /// ENG-E-0008 for nonfinite values.
    pub fn peak_steps(&self) -> EResult<Vec<usize>> {
        let motions = self.results.motions.iter();
        let steps = motions.map(|d| self.sum.peak_step(*d));
        steps.map(|found| Ok(found?.0)).collect()
    }

    /// The part of each mode, of the mass outside them, and of the static state in the
    /// displacement of a node.
    ///
    /// # Errors
    ///
    /// ENG-E-0003 if the node does not exist.
    pub fn parts(&self, node: NodeId) -> EResult<NodeParts> {
        let first = self.sum.responses.node(node)?;
        let rows = [0, 1, 2].map(|axis| self.sum.responses.row(first + axis));
        let TimeHistoryResults {
            periods,
            participation,
            motions,
            ..
        } = self.results;
        // The pattern of a mode is φ/ω², and those of the motions follow them.
        let mode = |j: usize, d: usize| {
            let omega = std::f64::consts::TAU / periods[j];
            rows.map(|(row, _)| row[j] * omega * omega * participation[j][d])
        };
        let modes = |d| (0..periods.len()).map(|j| mode(j, d)).collect();
        let rest = |d| rows.map(|(row, _)| row[periods.len() + d]);
        Ok(NodeParts {
            modes: (0..motions.len()).map(modes).collect(),
            rest: (0..motions.len()).map(rest).collect(),
            constant: rows.map(|(_, constant)| constant),
        })
    }
}
