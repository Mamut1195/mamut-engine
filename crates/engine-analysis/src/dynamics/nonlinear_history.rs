//! `timeHistory.nonlinear`: direct integration of a structure whose elements yield, crack, or
//! slide.
//!
//! With `P(u)` the force of the elements for their accepted history, `D(v)` that of the
//! damping, and F the loads, each step solves by Newton
//! `M a' + (1+α)[D(v') + P(u') − F'] − α[D(v) + P(u) − F] = 0`, with the displacements and
//! velocities of [`StepRule`]. The history of the elements is accepted only with equilibrium.
//! The factorization of a step is used again while no stiffness changes.
//!
//! A step without equilibrium is halved up to [`MAX_HALVINGS`] times, with the loads straight
//! inside it, and the next ones stay short until they are easy. If that is not enough the analysis ends there, keeps what it found, and says why.
//!
//! Rayleigh damping takes the stiffness at rest. Where an element yields, its part keeps the
//! damping of the elastic one, which can carry forces that the element no longer has; modal
//! damping does not have that part. Derivation in `provenance/ENG-ANL-017.md`.

use super::damping::{Dashpot, Elongation, StructuralDamping};
use super::direct_history::{observe, read, start, EnergyBalance, Observer, StepRule};
use super::excitation::{distinct, forces, Excitation, ExcitationHistory};
use super::invalid;
use super::matrices::{combine, lower, times, Matrices};
use super::modes::{dot, solve};
use crate::finite;
use crate::newton::{Evaluation, NewtonSystem};
use engine_assembly::LinearSystem;
use engine_contracts::{CaseRef, MassKind, SystemView};
use engine_core::math;
use engine_core::{EResult, EngineError, NodeId, Real};
use engine_linalg::{DMat, LinAlgBackend, SparseMatrix, SymFactorization, SymMatrix};
use engine_loads::mass::rigid_translation;

/// Halvings of one step before the analysis ends.
pub const MAX_HALVINGS: u32 = 10;
/// Iterations without a smaller unbalanced force before halving a step.
const PATIENCE: u32 = 5;
/// Iterations up to which the next step doubles again.
const EASY: usize = 4;
/// Changes of length of one correction.
const MAX_CUTS: u32 = 4;
/// Earlier iterations that improve a correction.
const DEPTH: usize = 4;
/// Velocity below which a damper with an exponent under one is linear, m/s.
const SLOW: Real = 1e-4;

/// Damper with the force `coefficient · |v|^exponent`, against the velocity between its ends.
#[derive(Clone, Debug, PartialEq)]
pub struct PowerDashpot {
    /// Ends, direction, and coefficient, N·(s/m)^exponent.
    pub dashpot: Dashpot,
    /// Above zero; 1 is a linear damper.
    pub exponent: Real,
}

/// Mode with its own damping, over the free displacements.
#[derive(Clone, Debug, PartialEq)]
pub struct DampedMode {
    /// Shape with `φᵀ M φ = 1`.
    pub shape: Vec<Real>,
    /// Angular frequency, rad/s.
    pub angular_frequency: Real,
    /// Damping ratio.
    pub ratio: Real,
}

/// Options without defaults.
#[derive(Clone, Debug)]
pub struct NonlinearHistoryOptions {
    /// Mass type.
    pub mass_kind: MassKind,
    /// Cases with their factors that act before the start and stay.
    pub gravity: Vec<(CaseRef, Real)>,
    /// Damping of the whole matrices, with the stiffness at rest.
    pub damping: StructuralDamping,
    /// Damping of some modes, which adds to it.
    pub modes: Vec<DampedMode>,
    /// Dampers whose force is not proportional to the velocity.
    pub dashpots: Vec<PowerDashpot>,
    /// Rule of integration.
    pub rule: StepRule,
    /// Time between the instants where the response is read, s.
    pub time_step: Real,
    /// Number of instants, with t = 0.
    pub steps: usize,
    /// Integration steps in each of them, at least one.
    pub substeps: usize,
    /// Greatest unbalanced force over the greatest of the elements, the inertia, and the loads.
    pub tolerance: Real,
    /// Newton iterations before halving a step.
    pub max_iterations: u32,
    /// Nodes whose motion is kept.
    pub observed: Vec<NodeId>,
}

/// The structure at one instant, in equilibrium.
pub struct Instant<'a> {
    /// Position, from 0.
    pub index: usize,
    /// Free displacements.
    pub free_displacements: &'a [Real],
    /// Histories in the order of the variable elements.
    pub element_states: &'a [Vec<Real>],
    /// Force of the elements on the ground along X, Y, and Z, N.
    pub base_force: [Real; 3],
    /// Cases with their factors: gravity and those that change in time.
    pub cases: &'a [(CaseRef, Real)],
}

/// Response in time. It ends before the last step if [`Self::stopped`] says why.
#[derive(Clone, Debug)]
pub struct NonlinearHistoryResults {
    /// Energy in each instant from t = 0. `strain` is the work of the elements, recoverable or
    /// not, and with `input` includes that of gravity.
    pub energy: Vec<EnergyBalance>,
    /// Force of the elements on the ground along X, Y, and Z, N.
    pub base_force: Vec<[Real; 3]>,
    /// Force of each linear damper and then of each other one, N, positive in tension.
    pub damper_forces: Vec<Vec<Real>>,
    /// Of each observed node: displacements, velocities, and absolute accelerations.
    pub motion: Vec<(NodeId, [Vec<[Real; 6]>; 3])>,
    /// Newton iterations of all the steps.
    pub iterations: usize,
    /// Factorizations of all the steps.
    pub factorizations: usize,
    /// Steps that were halved.
    pub halved: usize,
    /// Why the response ends before the last step.
    pub stopped: Option<EngineError>,
}

/// Nonlinear direct integration.
pub struct NonlinearHistory;

/// Matrices of the motion over the pattern of the tangent, and the forces that they need.
struct Motion {
    mass: SparseMatrix,
    viscous: SparseMatrix,
    modes: Vec<(Real, Vec<Real>)>,
    dampers: Vec<(Real, Elongation)>,
    /// Places and values in the pattern of a unit damper.
    places: Vec<Vec<(usize, Real)>>,
    /// Same as `mass` and `viscous`, over the pattern of the tangent.
    wide: [SparseMatrix; 2],
}

impl Motion {
    /// Force of the damping.
    fn damping(&self, v: &[Real]) -> EResult<Vec<Real>> {
        let mut force = times(&self.viscous, v)?;
        for (rate, shape) in &self.modes {
            let part = rate * dot(shape, v);
            for (sum, s) in force.iter_mut().zip(shape) {
                *sum += part * s;
            }
        }
        for (exponent, damper) in &self.dampers {
            let [pull, _] = power(damper.coefficient, *exponent, damper.of(v));
            for &(i, c) in &damper.terms {
                force[i] += pull * c;
            }
        }
        Ok(force)
    }
}

/// Force of a damper and its derivative.
fn power(coefficient: Real, exponent: Real, velocity: Real) -> [Real; 2] {
    let speed = velocity.abs();
    if exponent == 1.0 || speed == 0.0 && exponent > 1.0 {
        let slope = if exponent == 1.0 { coefficient } else { 0.0 };
        return [slope * velocity, slope];
    }
    if exponent < 1.0 && speed < SLOW {
        let slope = coefficient * math::powf(SLOW, exponent - 1.0);
        return [slope * velocity, slope];
    }
    let secant = coefficient * math::powf(speed, exponent - 1.0);
    [secant * velocity, exponent * secant]
}

/// Motion at an instant with its forces.
#[derive(Clone)]
struct State {
    u: Vec<Real>,
    v: Vec<Real>,
    a: Vec<Real>,
    /// Forces of the elements, of the damping, and of the loads.
    elements: Vec<Real>,
    damping: Vec<Real>,
    load: Vec<Real>,
}

/// Loads at an instant, over the free displacements, and their cases.
struct Load {
    force: Vec<Real>,
    cases: Vec<(CaseRef, Real)>,
}

/// Factorization that lasts while the stiffness does not change.
struct Kept {
    step: Real,
    tangents: Vec<DMat>,
    slopes: Vec<Real>,
    factor: Box<dyn SymFactorization>,
}

struct Run<'a, B> {
    system: &'a mut NewtonSystem<B>,
    motion: Motion,
    parameters: [Real; 3],
    tolerance: Real,
    max_iterations: u32,
    /// Greatest force of the whole history: a structure almost at rest has nothing to compare.
    scale: Real,
    kept: Option<Kept>,
    /// Of the last step: the next one starts with them.
    halvings: u32,
    iterations: usize,
    factorizations: usize,
}

impl NonlinearHistory {
    /// Public method identifier.
    pub const KIND: &'static str = "timeHistory.nonlinear";

    /// Applies gravity from the accepted state of `system`, and integrates from rest. `record`
    /// sees every instant, from t = 0.
    ///
    /// # Errors
    ///
    /// ENG-E-0010 for an invalid option, damping, or function, or an imposed support
    /// displacement; ENG-E-0003 for a missing case or node; ENG-E-0008 for nonfinite values;
    /// those of the iteration if gravity cannot be balanced. A step without equilibrium is not
    /// an error: see [`NonlinearHistoryResults::stopped`].
    pub fn run_with_check<B: LinAlgBackend>(
        system: &mut NewtonSystem<B>,
        excitations: &[ExcitationHistory<'_>],
        options: &NonlinearHistoryOptions,
        record: &mut dyn FnMut(&NewtonSystem<B>, &Instant<'_>) -> EResult<()>,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<NonlinearHistoryResults> {
        check()?;
        let parameters = options.rule.parameters()?;
        finite(&[options.time_step, options.tolerance])?;
        if options.substeps == 0
            || options.steps < 2
            || options.time_step <= 0.0
            || options.tolerance <= 0.0
            || options.max_iterations == 0
        {
            return Err(invalid(
                "the nonlinear integration needs two steps or more, and a positive time_step, substeps, tolerance, and max_iterations.",
            ));
        }
        let (sources, position) = distinct(excitations.iter().map(|e| &e.source));
        let sources_force = forces(&system.linear, options.mass_kind, &sources)?;
        let h = options.time_step / options.substeps as Real;
        let count = (options.steps - 1) * options.substeps + 1;
        let mut samples = vec![vec![0.0; count]; sources.len()];
        for (e, k) in excitations.iter().zip(&position) {
            finite(&[e.scale, e.delay])?;
            for (i, value) in samples[*k].iter_mut().enumerate() {
                *value += e.scale * read(e.function, i as Real * h - e.delay, h);
            }
        }
        // The stiffness at rest is that before gravity.
        let motion = motion(system, options, check)?;
        crate::pushover::hold(
            system,
            &options.gravity,
            options.tolerance,
            options.max_iterations,
            check,
        )?;
        let constraints = system.linear.constraints();
        let mut constant = vec![0.0; system.linear.dof_map().len()];
        for (case, factor) in &options.gravity {
            let force = system.linear.global_force(case, *factor)?;
            constant.iter_mut().zip(force).for_each(|(a, b)| *a += b);
        }
        let constant = constraints.project_force(&constant)?;
        let reduced = sources_force
            .iter()
            .map(|f| constraints.project_force(&f.global))
            .collect::<EResult<Vec<_>>>()?;
        let load = |i: usize| {
            let mut force = constant.clone();
            let mut cases = options.gravity.clone();
            for ((source, unit), series) in sources.iter().zip(&reduced).zip(&samples) {
                if let Excitation::Case(case) = source {
                    cases.push((case.clone(), series[i]));
                }
                for (sum, f) in force.iter_mut().zip(unit) {
                    *sum += series[i] * f;
                }
            }
            Load { force, cases }
        };
        let observed = observe(&system.linear, &options.observed, &sources_force)?;
        let rigid = [0, 1, 2].map(|axis| {
            let direction = std::array::from_fn(|i| if i == axis { 1.0 } else { 0.0 });
            let free = system.linear.constraints().free_dofs();
            // A plane has no third direction.
            rigid_translation(system.linear.dof_map(), direction).map_or_else(
                |_| vec![0.0; free.len()],
                |all| free.iter().map(|i| all[i.0 as usize]).collect(),
            )
        });

        let mut before = load(0);
        let u = system.linear.accepted_displacement().to_vec();
        let evaluation = system.evaluate(&u, &before.cases, &[], check)?;
        let n = u.len();
        let mut state = State {
            elements: system
                .linear
                .constraints()
                .project_force(&evaluation.internal)?,
            u,
            v: vec![0.0; n],
            a: vec![0.0; n],
            damping: vec![0.0; n],
            load: before.force.clone(),
        };
        let sudden: Vec<_> = before
            .force
            .iter()
            .zip(&constant)
            .map(|(f, c)| f - c)
            .collect();
        if sudden.iter().any(|f| *f != 0.0) {
            let matrices = Matrices {
                stiffness: lower(&system.tangent(&evaluation)?)?,
                mass: motion.mass.clone(),
            };
            let mut moved = vec![0.0; n];
            let none = vec![0.0; n];
            let mut still = none.clone();
            state.a = start(
                &mut system.linear,
                &matrices,
                &motion.viscous,
                &sudden,
                [&mut moved, &mut still],
                check,
            )?;
        }
        let scale = greatest(&state.elements).max(greatest(&state.load));
        let dampers = motion.dampers.len();
        let mut run = Run {
            system,
            motion,
            parameters,
            tolerance: options.tolerance,
            max_iterations: options.max_iterations,
            scale,
            kept: None,
            halvings: 0,
            iterations: 0,
            factorizations: 0,
        };
        let mut out = NonlinearHistoryResults {
            energy: Vec::with_capacity(options.steps),
            base_force: Vec::with_capacity(options.steps),
            damper_forces: vec![Vec::with_capacity(options.steps); dampers],
            motion: observed
                .iter()
                .map(|o| (o.node, [Vec::new(), Vec::new(), Vec::new()]))
                .collect(),
            iterations: 0,
            factorizations: 0,
            halved: 0,
            stopped: None,
        };
        let mut total = EnergyBalance::default();
        for i in 0..count {
            if i > 0 {
                let next = load(i);
                let (end, halvings) =
                    run.advance(&mut state, [&before, &next], h, &mut total, check)?;
                out.halved += usize::from(halvings > 0);
                if end.is_some() {
                    out.stopped = end;
                    break;
                }
                before = next;
            }
            if i % options.substeps != 0 {
                continue;
            }
            total.kinetic = dot(&state.v, &times(&run.motion.mass, &state.v)?) / 2.0;
            finite(&[total.kinetic, total.strain, total.damped, total.input])?;
            out.energy.push(total);
            let base_force = std::array::from_fn(|axis| dot(&rigid[axis], &state.elements));
            out.base_force.push(base_force);
            for (forces, (exponent, damper)) in
                out.damper_forces.iter_mut().zip(&run.motion.dampers)
            {
                forces.push(power(damper.coefficient, *exponent, damper.of(&state.v))[0]);
            }
            let ground: Vec<_> = samples.iter().map(|series| series[i]).collect();
            for (o, (_, motion)) in observed.iter().zip(&mut out.motion) {
                keep(o, motion, &state, &ground);
            }
            record(
                run.system,
                &Instant {
                    index: i / options.substeps,
                    base_force,
                    free_displacements: &state.u,
                    element_states: &run.system.accepted_states,
                    cases: &before.cases,
                },
            )?;
        }
        out.iterations = run.iterations;
        out.factorizations = run.factorizations;
        Ok(out)
    }
}

fn keep(o: &Observer, motion: &mut [Vec<[Real; 6]>; 3], state: &State, ground: &[Real]) {
    let [displacements, velocities, accelerations] = motion;
    displacements.push(o.read(&state.u));
    velocities.push(o.read(&state.v));
    let mut absolute = o.read(&state.a);
    for (direction, value) in o.ground.iter().zip(ground) {
        for (sum, g) in absolute.iter_mut().zip(direction) {
            *sum += g * value;
        }
    }
    accelerations.push(absolute);
}

/// Mass, damping, and dampers, from the system before it moves.
fn motion<B: LinAlgBackend>(
    system: &mut NewtonSystem<B>,
    options: &NonlinearHistoryOptions,
    check: &mut dyn FnMut() -> EResult<()>,
) -> EResult<Motion> {
    let u = system.linear.accepted_displacement().to_vec();
    let rest = system.evaluate(&u, &[], &[], check)?;
    let mut matrices = Matrices::of(&mut system.linear, options.mass_kind)?;
    matrices.stiffness = lower(&system.tangent(&rest)?)?;
    let constraints = system.linear.constraints();
    let map = system.linear.dof_map();
    let mut dampers = Vec::new();
    for dashpot in &options.damping.dashpots {
        dampers.push((1.0, dashpot.elongation(map, constraints)?));
    }
    for PowerDashpot { dashpot, exponent } in &options.dashpots {
        finite(&[*exponent])?;
        if *exponent <= 0.0 {
            return Err(invalid("the exponent of a damper must be positive."));
        }
        dampers.push((*exponent, dashpot.elongation(map, constraints)?));
    }
    let damping = &options.damping;
    let viscous = matrices.damping(constraints, damping.rayleigh, &damping.blocks, &[])?;
    let mut modes = Vec::with_capacity(options.modes.len());
    for mode in &options.modes {
        finite(&[mode.angular_frequency, mode.ratio])?;
        if mode.ratio < 0.0 || mode.angular_frequency < 0.0 || mode.shape.len() != u.len() {
            return Err(invalid(
                "modal damping needs ratios that are not negative, and one value per free displacement.",
            ));
        }
        let rate = 2.0 * mode.ratio * mode.angular_frequency;
        modes.push((rate, times(&matrices.mass, &mode.shape)?));
    }
    // Linear dampers work in the matrix too, but their force is a result of its own.
    let units = dampers.iter().map(|(_, damper)| {
        let one = Elongation {
            coefficient: 1.0,
            terms: damper.terms.clone(),
        };
        super::matrices::localized(constraints, u.len(), &[], &[one])
    });
    let units = units.collect::<EResult<Vec<_>>>()?;
    let mut all: Vec<_> = vec![(1.0, &matrices.mass), (1.0, &viscous)];
    all.extend(units.iter().map(|m| (1.0, m)));
    let plan = &mut system.plan;
    plan.widen(&combine(&all)?)?;
    let wide = [plan.widen(&matrices.mass)?, plan.widen(&viscous)?];
    let mut places = Vec::with_capacity(units.len());
    for unit in &units {
        let unit = plan.widen(unit)?;
        let values = unit.values().iter().copied().enumerate();
        places.push(values.filter(|(_, v)| *v != 0.0).collect());
    }
    Ok(Motion {
        mass: matrices.mass,
        viscous,
        modes,
        dampers,
        places,
        wide,
    })
}

impl<B: LinAlgBackend> Run<'_, B> {
    /// One step of duration `h`, halved where it needs to. Returns why it stopped, and the
    /// greatest number of halvings.
    fn advance(
        &mut self,
        state: &mut State,
        [from, to]: [&Load; 2],
        h: Real,
        total: &mut EnergyBalance,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<(Option<EngineError>, u32)> {
        let (mut done, mut most) = (0.0, self.halvings);
        let mut size = math::powi(0.5, self.halvings as i32);
        while done < 1.0 {
            // Powers of two add exactly, so the last part is exactly 1.
            let next = done + size;
            let part = |a: Real, b: Real| if next == 1.0 { b } else { a + next * (b - a) };
            let force = from.force.iter().zip(&to.force);
            let cases = from.cases.iter().zip(&to.cases);
            let goal = Load {
                force: force.map(|(a, b)| part(*a, *b)).collect(),
                cases: cases
                    .map(|((c, a), (_, b))| (c.clone(), part(*a, *b)))
                    .collect(),
            };
            let before = self.iterations;
            match self.step(state, &goal, h * size, check) {
                Ok(after) => {
                    for k in 0..state.u.len() {
                        let moved = (after.u[k] - state.u[k]) / 2.0;
                        total.input += moved * (state.load[k] + after.load[k]);
                        total.damped += moved * (state.damping[k] + after.damping[k]);
                        total.strain += moved * (state.elements[k] + after.elements[k]);
                    }
                    *state = after;
                    done = next;
                    let easy = self.iterations - before <= EASY;
                    if easy && self.halvings > 0 && done % (2.0 * size) == 0.0 {
                        size *= 2.0;
                        self.halvings -= 1;
                    }
                }
                Err(error) if !matches!(error.code, "ENG-E-0006" | "ENG-E-0007" | "ENG-E-0008") => {
                    return Err(error);
                }
                Err(error) if self.halvings == MAX_HALVINGS => return Ok((Some(error), most)),
                Err(_) => {
                    size *= 0.5;
                    self.halvings += 1;
                    most = most.max(self.halvings);
                }
            }
        }
        Ok((None, most))
    }

    fn step(
        &mut self,
        from: &State,
        goal: &Load,
        h: Real,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<State> {
        let [alpha, beta, gamma] = self.parameters;
        let n = from.u.len();
        let ahead: Vec<_> = (0..n)
            .map(|k| from.u[k] + h * from.v[k] + h * h * (0.5 - beta) * from.a[k])
            .collect();
        let faster: Vec<_> = (0..n)
            .map(|k| from.v[k] + h * (1.0 - gamma) * from.a[k])
            .collect();
        let kept: Vec<_> = (0..n)
            .map(|k| alpha / (1.0 + alpha) * (from.load[k] - from.damping[k] - from.elements[k]))
            .collect();
        let mut a = from.a.clone();
        let (mut now, mut evaluation, mut left, mut scale) =
            self.motion_at(&ahead, &faster, &kept, &a, goal, h, check)?;
        let mut secants = Secants::default();
        let mut best = (0, Real::INFINITY);
        for iteration in 0..=self.max_iterations {
            if greatest(&left) <= self.tolerance * scale.max(self.scale) {
                self.scale = self.scale.max(scale);
                self.system.linear.accept(&now.u)?;
                self.system.accepted_states = evaluation.states;
                return Ok(now);
            }
            let size = greatest(&left) / scale.max(self.scale);
            if size < best.1 {
                best = (iteration, size);
            }
            let stuck = iteration >= best.0 + PATIENCE && self.halvings < MAX_HALVINGS;
            if iteration == self.max_iterations || stuck {
                break;
            }
            check()?;
            self.iterations += 1;
            let plain = self.solve(&now, evaluation, &left, h, check)?;
            let correction = secants.improve(&plain, &left);
            let work = dot(&left, &correction);
            let first = a.clone();
            let mut part = 1.0;
            let mut cuts = 0;
            loop {
                for ((a, first), c) in a.iter_mut().zip(&first).zip(&correction) {
                    *a = first + part * c / (beta * h * h);
                }
                (now, evaluation, left, scale) =
                    self.motion_at(&ahead, &faster, &kept, &a, goal, h, check)?;
                let after = dot(&left, &correction);
                // Overshoots: the unbalanced force now opposes the correction as much as it
                // drove it.
                if after * work.signum() >= -0.9 * work.abs() || cuts == MAX_CUTS {
                    break;
                }
                part *= (work / (work - after)).clamp(0.1, 0.9);
                cuts += 1;
            }
            secants.moved(correction.iter().map(|c| part * c).collect());
        }
        Err(EngineError::new(
            "ENG-E-0007",
            format!(
                "Nonlinear time history: no equilibrium in {} iterations.",
                self.max_iterations
            ),
        ))
    }

    /// State with an acceleration, its evaluation, its unbalanced force over 1 + α, and the
    /// size of the forces.
    #[allow(clippy::too_many_arguments, clippy::type_complexity)]
    fn motion_at(
        &mut self,
        ahead: &[Real],
        faster: &[Real],
        kept: &[Real],
        a: &[Real],
        goal: &Load,
        h: Real,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<(State, Evaluation, Vec<Real>, Real)> {
        let [alpha, beta, gamma] = self.parameters;
        let n = a.len();
        let u: Vec<_> = (0..n).map(|k| ahead[k] + beta * h * h * a[k]).collect();
        let v: Vec<_> = (0..n).map(|k| faster[k] + gamma * h * a[k]).collect();
        finite(&u)?;
        let evaluation = self.system.evaluate(&u, &goal.cases, &[], check)?;
        let constraints = self.system.linear.constraints();
        let elements = constraints.project_force(&evaluation.internal)?;
        let damping = self.motion.damping(&v)?;
        let inertia = times(&self.motion.mass, a)?;
        let load = goal.force.clone();
        let left: Vec<_> = (0..n)
            .map(|k| load[k] - damping[k] - elements[k] - kept[k] - inertia[k] / (1.0 + alpha))
            .collect();
        finite(&left)?;
        let scale = greatest(&elements)
            .max(greatest(&inertia))
            .max(greatest(&load));
        let state = State {
            u,
            v,
            a: a.to_vec(),
            elements,
            damping,
            load,
        };
        Ok((state, evaluation, left, scale))
    }

    /// Correction of the displacements.
    fn solve(
        &mut self,
        now: &State,
        evaluation: Evaluation,
        left: &[Real],
        h: Real,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Vec<Real>> {
        let [alpha, beta, gamma] = self.parameters;
        let slopes = self.motion.dampers.iter();
        let slopes: Vec<_> = slopes
            .map(|(exponent, d)| power(d.coefficient, *exponent, d.of(&now.v))[1])
            .collect();
        let same = self.kept.as_ref().is_some_and(|k| {
            k.step == h && k.slopes == slopes && k.tangents == evaluation.tangents
        });
        if !same {
            let [mass, viscous] = &self.motion.wide;
            let (m, c) = (1.0 / (beta * h * h * (1.0 + alpha)), gamma / (beta * h));
            let pairs = mass.values().iter().zip(viscous.values());
            let mut extra: Vec<_> = pairs.map(|(a, b)| m * a + c * b).collect();
            for (slope, places) in slopes.iter().zip(&self.motion.places) {
                for &(at, value) in places {
                    extra[at] += c * slope * value;
                }
            }
            let extra = mass.with_values(extra)?;
            let blocks = evaluation.tangents.iter();
            let matrix: SymMatrix = self.system.plan.assemble(1.0, Some(&extra), blocks)?;
            let linear: &mut LinearSystem<B> = &mut self.system.linear;
            self.factorizations += 1;
            self.kept = Some(Kept {
                step: h,
                slopes,
                factor: linear.factorize_tangent(&matrix, check)?,
                tangents: evaluation.tangents,
            });
        }
        let factor = self.kept.as_ref().map(|k| k.factor.as_ref());
        let factor = factor.ok_or_else(|| invalid("missing factorization."))?;
        Ok(solve(factor, &[left.to_vec()], check)?.swap_remove(0))
    }
}

/// Changes in the last iterations of a step.
///
/// The tangent is symmetric, so it leaves out part of the change of a hinge with the axial force,
/// and alone it only nears the answer by a constant factor. What the unbalanced force did in the
/// last iterations tells the rest: Anderson's mixing, with the least squares in work.
#[derive(Default)]
struct Secants {
    /// Correction by the tangent, unbalanced force, and displacement that followed.
    last: Option<Change>,
    /// Differences between iterations of the first two, and the displacement between them.
    changes: Vec<Change>,
}

struct Change {
    correction: Vec<Real>,
    left: Vec<Real>,
    moved: Vec<Real>,
}

impl Secants {
    /// Correction that takes the last iterations into account.
    fn improve(&mut self, plain: &[Real], left: &[Real]) -> Vec<Real> {
        if let Some(last) = self.last.take() {
            let less = |a: &[Real], b: &[Real]| a.iter().zip(b).map(|(a, b)| a - b).collect();
            if self.changes.len() == DEPTH {
                self.changes.remove(0);
            }
            self.changes.push(Change {
                correction: less(plain, &last.correction),
                left: less(left, &last.left),
                moved: last.moved,
            });
        }
        self.last = Some(Change {
            correction: plain.to_vec(),
            left: left.to_vec(),
            moved: Vec::new(),
        });
        let mut out = plain.to_vec();
        for (part, change) in self.parts(plain, left).into_iter().zip(&self.changes) {
            let terms = change.correction.iter().zip(&change.moved);
            for (value, (a, b)) in out.iter_mut().zip(terms) {
                *value -= part * (a + b);
            }
        }
        out
    }

    /// Part of each change to take away; none if they do not tell.
    fn parts(&self, plain: &[Real], left: &[Real]) -> Vec<Real> {
        let n = self.changes.len();
        let work = |a: &Change, correction: &[Real], left: &[Real]| {
            0.5 * (dot(&a.correction, left) + dot(correction, &a.left))
        };
        let row = |a: &Change| {
            let others = self.changes.iter().map(|b| work(a, &b.correction, &b.left));
            others.chain([work(a, plain, left)]).collect::<Vec<_>>()
        };
        let mut rows: Vec<_> = self.changes.iter().map(row).collect();
        for k in 0..n {
            // Two changes along one line say the same.
            rows[k][k] *= 1.0 + 1e-10;
            let (above, below) = rows.split_at_mut(k + 1);
            let upper = &above[k];
            // Work that is not positive, or not a number, does not measure anything.
            if upper[k].partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
                return Vec::new();
            }
            for row in below {
                let factor = row[k] / upper[k];
                for (value, u) in row[k..].iter_mut().zip(&upper[k..]) {
                    *value -= factor * u;
                }
            }
        }
        let mut parts = vec![0.0; n];
        for i in (0..n).rev() {
            let known: Real = (i + 1..n).map(|j| rows[i][j] * parts[j]).sum();
            parts[i] = (rows[i][n] - known) / rows[i][i];
        }
        if parts.iter().all(|p| p.abs() <= 10.0) {
            parts
        } else {
            Vec::new()
        }
    }

    /// Displacement that followed the last correction.
    fn moved(&mut self, displacement: Vec<Real>) {
        if let Some(last) = &mut self.last {
            last.moved = displacement;
        }
    }
}

fn greatest(values: &[Real]) -> Real {
    values.iter().fold(0.0, |most, v| most.max(v.abs()))
}
