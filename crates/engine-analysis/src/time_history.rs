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

use crate::finite;
use crate::results::{station_extremes, CaseResults, MemberRecovery, SurfaceRecovery};
use crate::stories::Stories;
use engine_assembly::LinearSystem;
use engine_contracts::{CaseRef, MassKind};
use engine_core::math;
use engine_core::{DofIndex, EResult, EngineError, EntityRef, MemberId, NodeId, Real};
use engine_linalg::{DMat, LinAlgBackend, SparseMatrix};
use engine_loads::mass::rigid_translation;
use std::collections::BTreeMap;

// Steps of a block: short against the periods that matter, so that its range is narrow.
const BLOCK: usize = 32;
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
    /// Number of modes that respond dynamically.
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
        let count = options.mode_count;
        let spectrum = system.lowest_modes_with_check(options.mass_kind, count, check)?;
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
                for (value, a) in load.iter_mut().zip(motion.accelerations) {
                    *value += factor * a;
                }
            }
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
/// In a step, `−p = p0 + s t` has the particular solution
/// `(p0 + s t)/ω² − 2 ζ s/ω³`; the rest is a free vibration.
fn oscillator(
    eigenvalue: Real,
    damping: Real,
    step: Real,
    divisions: usize,
    load: &[Real],
) -> Motion {
    let omega = math::sqrt(eigenvalue);
    let ratio = math::sqrt(1.0 - damping * damping);
    let part = step / divisions as Real;
    let (sine, cosine) = math::sin_cos(omega * ratio * part);
    let decay = math::exp(-damping * omega * part);
    let (sine, cosine) = (decay * sine / ratio, decay * cosine);
    let (mut q, mut velocity) = (0.0, 0.0);
    let mut result = Motion {
        elastic: Vec::with_capacity(load.len() * divisions),
        accelerations: Vec::with_capacity(load.len()),
    };
    for (i, &p) in load.iter().enumerate() {
        if i > 0 {
            let (first, last) = (-load[i - 1], -p);
            let slope = (last - first) / step;
            let lag = 2.0 * damping * slope / (omega * eigenvalue);
            for k in 1..=divisions {
                let start = first + slope * part * (k - 1) as Real;
                let end = if k == divisions {
                    last
                } else {
                    first + slope * part * k as Real
                };
                let x = q - (start / eigenvalue - lag);
                let v = velocity - slope / eigenvalue;
                q = (cosine + damping * sine) * x + sine / omega * v + (end / eigenvalue - lag);
                velocity = (cosine - damping * sine) * v - omega * sine * x + slope / eigenvalue;
                result.elastic.push(eigenvalue * q);
            }
        } else {
            result.elastic.push(0.0);
        }
        result
            .accelerations
            .push(-p - 2.0 * damping * omega * velocity - eigenvalue * q);
    }
    result
}

/// Static response that accompanies the ground motion, such as factored gravity.
#[derive(Clone, Debug)]
pub struct StaticState {
    results: CaseResults,
    /// Force on the ground, global `[X, Y, Z]`.
    base: [Real; 3],
}

impl StaticState {
    /// Solves the sum of these load cases, each one multiplied by its factor.
    ///
    /// `members` and `surfaces` carry the loads of all of them, already multiplied. Loaded
    /// members are read at 17 sections besides the critical ones, because the ground motion
    /// moves the section of the greatest moment.
    ///
    /// # Errors
    ///
    /// Those of the static solution and of [`CaseResults::recover`].
    pub fn solve_with_check<B: LinAlgBackend>(
        system: &mut LinearSystem<B>,
        terms: &[(CaseRef, Real)],
        members: &[MemberRecovery<'_>],
        surfaces: &[SurfaceRecovery<'_>],
        stories: &Stories,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Self> {
        let size = system.dof_map().len();
        let mut free = vec![0.0; system.constraints().free_dofs().len()];
        let (mut nodal, mut force) = (vec![0.0; size], vec![0.0; size]);
        for ((case, factor), solution) in terms
            .iter()
            .zip(system.solve_cases_with_check(terms, check)?)
        {
            add(&mut free, &solution);
            add(&mut nodal, &system.global_nodal_force(case, *factor)?);
            add(&mut force, &system.global_force(case, *factor)?);
        }
        let sections: Vec<_> = (0..=16).map(|i| Real::from(i) / 16.0).collect();
        let members: Vec<_> = members
            .iter()
            .map(|m| MemberRecovery {
                stations: (!m.loads.is_empty()).then_some(sections.as_slice()),
                ..*m
            })
            .collect();
        let results = CaseResults::recover_force(
            CaseRef("static".into()),
            system,
            &free,
            (&nodal, &force),
            &members,
            surfaces,
            stories,
            check,
        )?;
        Ok(Self {
            results,
            base: resultant(system, &force)?,
        })
    }
}

fn add(sum: &mut [Real], values: &[Real]) {
    for (sum, value) in sum.iter_mut().zip(values) {
        *sum += value;
    }
}

/// Sum of the translational components of a global force. In equilibrium the ground
/// receives it, through supports or through springs.
fn resultant<B: LinAlgBackend>(system: &LinearSystem<B>, force: &[Real]) -> EResult<[Real; 3]> {
    let mut sum = [0.0; 3];
    for (i, value) in force.iter().enumerate() {
        let (_, dof) = system.dof_map().label(DofIndex(i as u32))?;
        if let Some(axis) = sum.get_mut(dof.index()) {
            *axis += value;
        }
    }
    finite(&sum)?;
    Ok(sum)
}

fn multiply(matrix: &SparseMatrix, vector: &[Real]) -> EResult<Vec<Real>> {
    let mut result = vec![0.0; matrix.rows()];
    for (row, out) in result.iter_mut().enumerate() {
        for p in matrix.row_offsets()[row]..matrix.row_offsets()[row + 1] {
            *out += matrix.values()[p] * vector[matrix.column_indices()[p]];
        }
    }
    finite(&result)?;
    Ok(result)
}

fn dot(a: &[Real], b: &[Real]) -> EResult<Real> {
    let sum = a.iter().zip(b).map(|(a, b)| a * b).sum();
    finite(&[sum])?;
    Ok(sum)
}

/// Adds `Σ_j values[j] series[j][t]` over a block of steps.
fn accumulate(sum: &mut [Real], first: usize, values: &[Real], series: &[&[Real]]) {
    // Four series per pass touch the sum once; the order of the additions is the same.
    for (v, group) in values.chunks_exact(4).zip(series.chunks_exact(4)) {
        let [p, q, r, s] = [0, 1, 2, 3].map(|j| &group[j][first..first + sum.len()]);
        for (i, sum) in sum.iter_mut().enumerate() {
            *sum = *sum + v[0] * p[i] + v[1] * q[i] + v[2] * r[i] + v[3] * s[i];
        }
    }
    let done = values.len() - values.len() % 4;
    for (value, series) in values[done..].iter().zip(&series[done..]) {
        for (sum, c) in sum.iter_mut().zip(&series[first..]) {
            *sum += value * c;
        }
    }
}

/// Coefficients in time with their range in each block of steps.
///
/// The ranges bound a response in a block without computing it: most blocks cannot hold
/// its extremes.
struct Search<'a> {
    series: Vec<&'a [Real]>,
    /// Greatest and least coefficient of each block, by series.
    ranges: Vec<[Vec<Real>; 2]>,
    /// Greatest magnitude of each series.
    peaks: Vec<Real>,
    bounds: [Vec<Real>; 2],
}

impl<'a> Search<'a> {
    fn new(series: Vec<&'a [Real]>) -> Self {
        let peaks = series
            .iter()
            .map(|values| greatest(values).abs().max(least(values).abs()))
            .collect();
        let ranges = series
            .iter()
            .map(|values| {
                let blocks = values.chunks(BLOCK);
                [
                    blocks.clone().map(greatest).collect(),
                    blocks.map(least).collect(),
                ]
            })
            .collect();
        Self {
            series,
            ranges,
            peaks,
            bounds: [vec![], vec![]],
        }
    }

    /// Greatest and least value of `Σ_j row[j] series[j][t]`.
    fn extremes(&mut self, row: &[Real]) -> [Real; 2] {
        let steps = self.series.first().map_or(0, |s| s.len());
        let blocks = steps.div_ceil(BLOCK);
        let [upper, lower] = &mut self.bounds;
        for bound in [&mut *upper, &mut *lower] {
            bound.clear();
            bound.resize(blocks, 0.0);
        }
        for (value, [high, low]) in row.iter().zip(&self.ranges) {
            let (high, low) = if *value < 0.0 {
                (low, high)
            } else {
                (high, low)
            };
            for (bound, c) in upper.iter_mut().zip(high) {
                *bound += value * c;
            }
            for (bound, c) in lower.iter_mut().zip(low) {
                *bound += value * c;
            }
        }
        // Rounding of the bounds and of the response itself.
        let sizes = row.iter().zip(&self.peaks).map(|(v, peak)| v.abs() * peak);
        let slack = 4.0 * row.len() as Real * Real::EPSILON * sizes.sum::<Real>();
        let (mut max, mut min) = (Real::NEG_INFINITY, Real::INFINITY);
        let mut visit = |block: usize| {
            let first = block * BLOCK;
            let mut buffer = [0.0; BLOCK];
            let sum = &mut buffer[..BLOCK.min(steps - first)];
            accumulate(sum, first, row, &self.series);
            max = max.max(greatest(sum));
            min = min.min(least(sum));
            [max, min]
        };
        // The most promising blocks first: they discard the others.
        let [high, low] = [greatest(upper), least(lower)];
        let start = upper.iter().position(|&v| v == high).unwrap_or(0);
        visit(start);
        let start = lower.iter().position(|&v| v == low).unwrap_or(0);
        let mut found = visit(start);
        for (block, (upper, lower)) in upper.iter().zip(&*lower).enumerate() {
            if upper + slack > found[0] || lower - slack < found[1] {
                found = visit(block);
            }
        }
        found
    }
}

fn greatest(values: &[Real]) -> Real {
    extreme(values, Real::NEG_INFINITY, |a, b| if b > a { b } else { a })
}

fn least(values: &[Real]) -> Real {
    extreme(values, Real::INFINITY, |a, b| if b < a { b } else { a })
}

/// Reduction in four lanes, which the compiler can vectorize.
fn extreme(values: &[Real], start: Real, pick: impl Fn(Real, Real) -> Real) -> Real {
    let mut lanes = [start; 4];
    let groups = values.chunks_exact(4);
    let rest = groups.remainder().iter();
    for group in groups {
        for (lane, value) in lanes.iter_mut().zip(group) {
            *lane = pick(*lane, *value);
        }
    }
    rest.chain(&lanes).fold(start, |a, &b| pick(a, b))
}

/// Visits every response of a case, always in the same order.
fn responses(case: &mut CaseResults, mut visit: impl FnMut(&mut Real)) {
    for node in &mut case.nodes {
        node.displacements.iter_mut().for_each(&mut visit);
        node.reactions.iter_mut().for_each(&mut visit);
    }
    for member in &mut case.members {
        member.end_forces_local.iter_mut().for_each(&mut visit);
        for station in &mut member.stations {
            station.forces_local.iter_mut().for_each(&mut visit);
        }
    }
    for point in case.surfaces.iter_mut().flat_map(|s| &mut s.points) {
        point.resultants.iter_mut().for_each(&mut visit);
    }
    for story in &mut case.stories {
        story.visit(&mut visit);
    }
}

impl TimeHistoryResults {
    fn coefficients(&self) -> Vec<&[Real]> {
        let patterns = self.patterns.iter();
        patterns.map(|p| p.coefficients.as_slice()).collect()
    }

    /// Response of every node, member, surface, and story to each static pattern, plus `state`.
    ///
    /// `members` and `surfaces` have no loads: those of `state` are already in it.
    ///
    /// # Errors
    ///
    /// Those of [`CaseResults::recover`].
    pub fn recover<'a, B: LinAlgBackend>(
        &'a self,
        system: &LinearSystem<B>,
        members: &[MemberRecovery<'_>],
        surfaces: &[SurfaceRecovery<'_>],
        stories: &Stories,
        state: Option<&StaticState>,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Recovery<'a>> {
        // The same sections as in the static state.
        let sections: BTreeMap<_, Vec<_>> = state
            .iter()
            .flat_map(|s| &s.results.members)
            .map(|m| (m.id, m.stations.iter().map(|s| s.position).collect()))
            .collect();
        let members: Vec<_> = members
            .iter()
            .map(|m| MemberRecovery {
                stations: sections.get(&m.id).map(Vec::as_slice).or(m.stations),
                ..*m
            })
            .collect();
        let columns = self.patterns.len();
        // One row per response and one column per pattern.
        let mut rows = Vec::new();
        let mut last = None;
        for (column, pattern) in self.patterns.iter().enumerate() {
            let mut part = CaseResults::recover_force(
                CaseRef(String::new()),
                system,
                &pattern.free,
                (&pattern.force, &pattern.force),
                &members,
                surfaces,
                stories,
                check,
            )?;
            if column == 0 {
                let mut count = 0;
                responses(&mut part, |_| count += 1);
                rows.resize(count * columns, 0.0);
            }
            let mut slots = rows.iter_mut().skip(column).step_by(columns);
            responses(&mut part, |value| {
                if let Some(slot) = slots.next() {
                    *slot = *value;
                }
            });
            last = Some(part);
        }
        let mut shape = last.ok_or_else(|| invalid("there are no responses."))?;
        responses(&mut shape, |value| *value = 0.0);
        let mut base = [0.0; 3];
        if let Some(state) = state {
            shape = state.results.clone();
            base = state.base;
        }
        let mut constant = Vec::with_capacity(rows.len() / columns);
        responses(&mut shape, |value| constant.push(*value));
        if constant.len() * columns != rows.len() {
            return Err(invalid("the static state belongs to another model."));
        }
        Ok(Recovery {
            history: self,
            shape,
            rows,
            constant,
            resultants: self
                .patterns
                .iter()
                .map(|p| resultant(system, &p.force))
                .collect::<EResult<_>>()?,
            base,
        })
    }

    /// `Σ_j values[j]` by the coefficients, at the record points.
    fn series(&self, values: &[Real]) -> EResult<Vec<Real>> {
        let mut sum = vec![0.0; (self.steps - 1) * self.divisions + 1];
        accumulate(&mut sum, 0, values, &self.coefficients());
        finite(&sum)?;
        Ok(sum.into_iter().step_by(self.divisions).collect())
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
#[derive(Clone, Debug)]
pub struct Recovery<'a> {
    history: &'a TimeHistoryResults,
    /// Its values are those of the static state.
    shape: CaseResults,
    rows: Vec<Real>,
    constant: Vec<Real>,
    /// Force on the ground of each pattern.
    resultants: Vec<[Real; 3]>,
    base: [Real; 3],
}

impl Recovery<'_> {
    /// Names of the cases that [`Self::extremes`] returns.
    pub const NAMES: [&'static str; 2] = ["maximum", "minimum"];

    fn case(&self, name: &str, values: impl IntoIterator<Item = Real>) -> EResult<CaseResults> {
        let mut case = self.shape.clone();
        case.case = CaseRef(name.into());
        let mut values = values.into_iter();
        let mut valid = true;
        responses(&mut case, |slot| {
            if let Some(value) = values.next() {
                valid &= value.is_finite();
                *slot = value;
            }
        });
        if !valid {
            finite(&[Real::NAN])?;
        }
        for member in &mut case.members {
            member.extremes = station_extremes(&member.stations)?;
        }
        Ok(case)
    }

    /// Greatest and least value in time of every response, in that order.
    ///
    /// Each value has its own instant: the values of a case do not act together.
    ///
    /// # Errors
    ///
    /// ENG-E-0008 for nonfinite values, and those of `check`.
    pub fn extremes(&self, check: &mut dyn FnMut() -> EResult<()>) -> EResult<[CaseResults; 2]> {
        let mut search = Search::new(self.history.coefficients());
        let mut found = Vec::with_capacity(self.constant.len());
        let rows = self.rows.chunks_exact(self.history.patterns.len());
        for (i, (row, constant)) in rows.zip(&self.constant).enumerate() {
            if i % BLOCK == 0 {
                check()?;
            }
            found.push(search.extremes(row).map(|value| value + constant));
        }
        let side = |i: usize| self.case(Self::NAMES[i], found.iter().map(|f| f[i]));
        Ok([side(0)?, side(1)?])
    }

    /// Every response at a record point: values that act together, in equilibrium with the
    /// inertia and damping of that instant.
    ///
    /// # Errors
    ///
    /// ENG-E-0010 if the record does not have the step; ENG-E-0008 for nonfinite values.
    pub fn at(&self, name: &str, step: usize) -> EResult<CaseResults> {
        if step >= self.history.steps {
            return Err(invalid("the record does not have that step."));
        }
        let coefficients: Vec<_> = self
            .history
            .patterns
            .iter()
            .map(|p| p.coefficients[step * self.history.divisions])
            .collect();
        let rows = self.rows.chunks_exact(coefficients.len());
        let values = rows.zip(&self.constant).map(|(row, constant)| {
            let moving: Real = row.iter().zip(&coefficients).map(|(a, b)| a * b).sum();
            moving + constant
        });
        self.case(name, values)
    }

    /// Force on the ground in each step, global `[X, Y, Z]`, N.
    ///
    /// # Errors
    ///
    /// ENG-E-0008 for nonfinite values.
    pub fn base_shear(&self) -> EResult<Vec<[Real; 3]>> {
        let mut result = vec![self.base; self.history.steps];
        for axis in 0..3 {
            let values: Vec<_> = self.resultants.iter().map(|r| r[axis]).collect();
            for (row, value) in result.iter_mut().zip(self.history.series(&values)?) {
                row[axis] += value;
            }
        }
        Ok(result)
    }

    /// For each motion, the step with the greatest base shear along it, without the static
    /// state.
    ///
    /// # Errors
    ///
    /// ENG-E-0008 for nonfinite values.
    pub fn peak_steps(&self) -> EResult<Vec<usize>> {
        let mut steps = Vec::with_capacity(self.history.motions.len());
        for d in &self.history.motions {
            let along = |r: &[Real; 3]| r[0] * d[0] + r[1] * d[1] + r[2] * d[2];
            let values: Vec<_> = self.resultants.iter().map(along).collect();
            let mut peak = (0, 0.0);
            for (step, value) in self.history.series(&values)?.into_iter().enumerate() {
                if value.abs() > peak.1 {
                    peak = (step, value.abs());
                }
            }
            steps.push(peak.0);
        }
        Ok(steps)
    }

    /// Displacements of a node in each step relative to the ground,
    /// `[Ux, Uy, Uz, Rx, Ry, Rz]`, in m and rad.
    ///
    /// # Errors
    ///
    /// ENG-E-0003 if the node does not exist.
    pub fn displacements(&self, node: NodeId) -> EResult<Vec<[Real; 6]>> {
        // Each node has 6 displacements and 6 reactions, before anything else.
        let index = self
            .shape
            .nodes
            .iter()
            .position(|n| n.id == node)
            .ok_or_else(|| missing(EntityRef::Node(node)))?;
        let mut result = vec![[0.0; 6]; self.history.steps];
        for k in 0..6 {
            for (row, value) in result.iter_mut().zip(self.response(12 * index + k)?) {
                row[k] = value;
            }
        }
        Ok(result)
    }

    /// Local end actions of a member in each step, as in `MemberResult::end_forces_local`.
    /// The values of a step act together.
    ///
    /// # Errors
    ///
    /// ENG-E-0003 if the member does not exist.
    pub fn end_forces(&self, member: MemberId) -> EResult<Vec<Vec<Real>>> {
        let mut first = 12 * self.shape.nodes.len();
        for m in &self.shape.members {
            let count = m.end_forces_local.len();
            if m.id == member {
                let mut result = vec![Vec::with_capacity(count); self.history.steps];
                for k in 0..count {
                    for (row, value) in result.iter_mut().zip(self.response(first + k)?) {
                        row.push(value);
                    }
                }
                return Ok(result);
            }
            first += count + 6 * m.stations.len();
        }
        Err(missing(EntityRef::Member(member)))
    }

    /// One response at the record points, by its position in [`responses`].
    fn response(&self, index: usize) -> EResult<Vec<Real>> {
        let columns = self.history.patterns.len();
        let row = &self.rows[index * columns..][..columns];
        let mut values = self.history.series(row)?;
        for value in &mut values {
            *value += self.constant[index];
        }
        finite(&values)?;
        Ok(values)
    }
}

fn missing(entity: EntityRef) -> EngineError {
    let mut error = EngineError::new(
        "ENG-E-0003",
        "Time history: a requested node or member does not exist.",
    );
    error.entities.push(entity);
    error
}
