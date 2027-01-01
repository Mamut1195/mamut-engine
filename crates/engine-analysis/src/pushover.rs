//! `static.pushover`: constant loads and then a lateral pattern pushed by displacement.
//!
//! The unknowns are the displacements and the factor λ of the pattern. Each step imposes the
//! displacement of one control DOF, so the curve continues past the greatest resistance,
//! where a load-controlled analysis stops. With one factorization per iteration:
//! K δr = R, K δf = F, δλ = (target − u_c − δr_c) / δf_c, δu = δr + δλ δf. The control may also be
//! a sum of displacements with weights, `u_c = cᵀu`, such as the one along an angle in plan. Where the lateral
//! force no longer grows K is singular: then a spring at the control DOF that pulls to its target
//! joins K and R, which changes nothing at the solution.
//!
//! Fibers that crack, close, and crush change the stiffness at once, so complete corrections
//! can repeat the same states forever. A correction is cut or stretched to where the
//! unbalanced forces stop working on it, which is the least energy along it. A step starts
//! where the last one leads; if that fails, at the accepted state; and then with complete
//! corrections.
//!
//! A step that does not converge is halved, up to [`MAX_HALVINGS`] times, always from the
//! last accepted state. If there is no equilibrium nearby, as when a column crushes, the
//! closest one farther ahead in the step is taken. Without any, the analysis ends there and
//! says why.
//! Derivation in `provenance/ENG-ANL-010.md`.

use crate::{
    finite,
    newton::{free_residual, Evaluation, NewtonSystem},
    secants::Secants,
    softening::{Softening, PATIENCE},
};
use engine_contracts::{CaseRef, SystemView};
use engine_core::{DofIndex, EResult, EngineError, Real};
use engine_linalg::{LinAlgBackend, SymMatrix};

/// Halvings of one requested step before the analysis ends.
pub const MAX_HALVINGS: u32 = 5;
/// Changes of length of one correction.
const MAX_CUTS: u32 = 6;

/// Explicit options of [`Pushover::run_with_check`].
#[derive(Clone, Debug, PartialEq)]
pub struct PushoverOptions {
    /// Cases and factors applied first and then held, such as gravity.
    pub gravity: Vec<(CaseRef, Real)>,
    /// Cases and factors of the lateral pattern that λ multiplies.
    pub lateral: Vec<(CaseRef, Real)>,
    /// Nodal forces by global index that add to that pattern; empty without them.
    pub forces: Vec<Real>,
    /// Controlled displacement, as global indices and their weights: one alone, or the sum of
    /// several, such as `cos θ` of X and `sin θ` of Y. Some must be free, or follow a free one.
    pub control: Vec<(DofIndex, Real)>,
    /// Displacements the control DOF visits in order, m or rad. Several make cycles.
    pub targets: Vec<Real>,
    /// Greatest increment between reported points, positive.
    pub step: Real,
    /// Displacements whose state is kept the first time that the curve goes through them. Each
    /// one adds a point to the curve.
    pub states: Vec<Real>,
    /// Greatest residual over the greatest internal or constant force.
    pub tolerance: Real,
    /// Iterations before halving.
    pub max_iterations: u32,
}

/// One point of the curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PushoverStep {
    /// Displacement of the control DOF, m or rad.
    pub displacement: Real,
    /// Factor of the lateral pattern.
    pub load_factor: Real,
    /// Iterations since the previous point, including those of halved steps.
    pub iterations: u32,
}

/// Equilibrium state to recover results from.
#[derive(Clone, Debug, PartialEq)]
pub struct PushoverState {
    /// Factor of the lateral pattern.
    pub load_factor: Real,
    /// Free displacements, m/rad.
    pub free_displacements: Vec<Real>,
    /// Histories in the order of the variable elements.
    pub element_states: Vec<Vec<Real>>,
}

/// Curve and its three notable states.
#[derive(Clone, Debug)]
pub struct PushoverResults {
    /// From the end of gravity, with λ = 0, to the last point reached.
    pub steps: Vec<PushoverStep>,
    /// After gravity.
    pub gravity: PushoverState,
    /// Greatest |λ| among the points of the curve.
    pub peak: PushoverState,
    /// Last point.
    pub last: PushoverState,
    /// Those of [`PushoverOptions::states`], in that order; `None` where the curve does not go.
    pub states: Vec<Option<PushoverState>>,
    /// Why the curve ends before the last target.
    pub stopped: Option<EngineError>,
}

/// Displacement-controlled nonlinear static analysis.
pub struct Pushover;

/// Loads of a step: `part` of gravity + λ `lateral`, with the control displacement if any.
struct Goal {
    part: Real,
    /// Displacement of the control.
    control: Option<Real>,
}

/// Accepted path: the system and what moves with it.
struct Path<'a, B> {
    system: &'a mut NewtonSystem<B>,
    options: &'a PushoverOptions,
    /// Free displacements that make up the control, with their weights.
    control: Vec<(usize, Real)>,
    gravity: Vec<Real>,
    lateral: Vec<Real>,
    load_factor: Real,
    /// Free displacements and λ before the last accepted part, if λ was free.
    before: Option<(Vec<Real>, Real)>,
    check: &'a mut dyn FnMut() -> EResult<()>,
}

/// How a Newton solution starts and moves.
#[derive(Clone, Copy)]
struct Attempt {
    /// Starts ahead, where the last accepted part leads if it continues.
    ahead: bool,
    /// Fits the length of the corrections to the least energy along them.
    search: bool,
    /// Starts with the steady stiffness of the elements that soften.
    steady: bool,
}

const ATTEMPTS: [Attempt; 3] = [
    Attempt {
        ahead: true,
        search: true,
        steady: false,
    },
    Attempt {
        ahead: false,
        search: true,
        steady: true,
    },
    Attempt {
        ahead: false,
        search: false,
        steady: true,
    },
];

impl Pushover {
    /// Method identifier.
    pub const KIND: &'static str = "static.pushover";

    /// Runs from the accepted state of `system`, normally the initial one.
    ///
    /// ENG-E-0010 for invalid options or a control DOF that is not free; ENG-E-0003 for a
    /// missing case; the error of the iteration if gravity cannot be balanced. Once there
    /// is a curve, a step that fails is reported in [`PushoverResults::stopped`].
    pub fn run_with_check<B: LinAlgBackend>(
        system: &mut NewtonSystem<B>,
        options: &PushoverOptions,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<PushoverResults> {
        Self::run_with_record(system, options, &mut |_, _| Ok(()), check)
    }

    /// [`Self::run_with_check`] that also gives each point of the curve to `record`, with the
    /// system in equilibrium there: its accepted displacements and histories. An error of
    /// `record` ends the analysis.
    pub fn run_with_record<B: LinAlgBackend>(
        system: &mut NewtonSystem<B>,
        options: &PushoverOptions,
        record: &mut dyn FnMut(&NewtonSystem<B>, &PushoverStep) -> EResult<()>,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<PushoverResults> {
        let invalid = |message: &str| EngineError::new("ENG-E-0010", message);
        finite(&options.targets)?;
        finite(&options.states)?;
        finite(&options.forces)?;
        finite(&[options.step, options.tolerance])?;
        if options.targets.is_empty()
            || options.step <= 0.0
            || options.tolerance <= 0.0
            || options.max_iterations == 0
        {
            return Err(invalid(
                "Pushover: targets, step, tolerance, and iterations must be positive.",
            ));
        }
        let control = controlled(system, &options.control)?;
        if options.forces.len() > system.linear.dof_map().len()
            || options.lateral.is_empty() && options.forces.is_empty()
        {
            return Err(invalid(
                "Pushover: the lateral pattern needs a case, or one force per displacement.",
            ));
        }
        let mut path = Path::new(system, options, control.clone(), check)?;
        let (_, iterations, failure) = path.advance(|part| Goal {
            part,
            control: None,
        })?;
        if let Some(error) = failure {
            return Err(error);
        }
        let start = path.state();
        let mut at = along(&start.free_displacements, &control);
        let mut steps = vec![PushoverStep {
            displacement: at,
            load_factor: 0.0,
            iterations,
        }];
        record(path.system, &steps[0])?;
        let mut peak = start.clone();
        let mut stopped = None;
        let mut states: Vec<Option<PushoverState>> = options
            .states
            .iter()
            .map(|d| (*d == at).then(|| start.clone()))
            .collect();
        'targets: for &target in &options.targets {
            let (from, length) = (at, target - at);
            // The margin keeps 0.3/0.1 at three steps.
            let count = (length.abs() / options.step - 1e-9).ceil().max(0.0);
            let mut points: Vec<Real> = (1..=count as usize)
                .map(|i| match i as Real {
                    i if i == count => target,
                    i => from + length * (i / count),
                })
                .collect();
            let inside = |d: &Real| (*d - from) * (*d - target) < 0.0 && !points.contains(d);
            let asked: Vec<_> = options.states.iter().copied().filter(inside).collect();
            points.extend(asked);
            points.sort_by(|a, b| ((a - from) * length).total_cmp(&((b - from) * length)));
            points.dedup();
            for to in points {
                let start = at;
                let (done, iterations, failure) = path.advance(|part| Goal {
                    part: 1.0,
                    control: Some(start + (to - start) * part),
                })?;
                if done > 0.0 {
                    at = start + (to - start) * done;
                    let step = PushoverStep {
                        displacement: at,
                        load_factor: path.load_factor,
                        iterations,
                    };
                    record(path.system, &step)?;
                    steps.push(step);
                    if path.load_factor.abs() > peak.load_factor.abs() {
                        peak = path.state();
                    }
                    for (state, asked) in states.iter_mut().zip(&options.states) {
                        if state.is_none() && *asked == at {
                            *state = Some(path.state());
                        }
                    }
                }
                if failure.is_some() {
                    stopped = failure;
                    break 'targets;
                }
            }
        }
        Ok(PushoverResults {
            steps,
            gravity: start,
            peak,
            last: path.state(),
            states,
            stopped,
        })
    }
}

/// Applies some cases from the accepted state of `system`, halving where it needs to. The error
/// is that of the iteration if they cannot be balanced.
pub(crate) fn hold<B: LinAlgBackend>(
    system: &mut NewtonSystem<B>,
    cases: &[(CaseRef, Real)],
    tolerance: Real,
    max_iterations: u32,
    check: &mut dyn FnMut() -> EResult<()>,
) -> EResult<()> {
    let options = PushoverOptions {
        gravity: cases.to_vec(),
        lateral: vec![],
        forces: vec![],
        control: vec![],
        targets: vec![],
        step: 1.0,
        states: vec![],
        tolerance,
        max_iterations,
    };
    let mut path = Path::new(system, &options, vec![], check)?;
    let still = |part| Goal {
        part,
        control: None,
    };
    let (_, _, failure) = path.advance(still)?;
    failure.map_or(Ok(()), Err)
}

impl<'a, B: LinAlgBackend> Path<'a, B> {
    fn new(
        system: &'a mut NewtonSystem<B>,
        options: &'a PushoverOptions,
        control: Vec<(usize, Real)>,
        check: &'a mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Self> {
        let sum = |mut total: Vec<Real>, cases: &[(CaseRef, Real)]| -> EResult<Vec<Real>> {
            total.resize(system.linear.dof_map().len(), 0.0);
            for (case, factor) in cases {
                let force = system.linear.global_force(case, *factor)?;
                for (sum, value) in total.iter_mut().zip(force) {
                    *sum += value;
                }
            }
            finite(&total)?;
            Ok(total)
        };
        let gravity = sum(vec![], &options.gravity)?;
        let lateral = sum(options.forces.clone(), &options.lateral)?;
        Ok(Self {
            system,
            options,
            control,
            gravity,
            lateral,
            load_factor: 0.0,
            before: None,
            check,
        })
    }

    fn state(&self) -> PushoverState {
        PushoverState {
            load_factor: self.load_factor,
            free_displacements: self.system.linear.accepted_displacement().to_vec(),
            element_states: self.system.accepted_states.clone(),
        }
    }

    /// Goes from the accepted state to `goal(1)`, halving when needed. Returns the part
    /// accepted, the iterations, and why it did not reach the end.
    fn advance(
        &mut self,
        goal: impl Fn(Real) -> Goal,
    ) -> EResult<(Real, u32, Option<EngineError>)> {
        let (mut done, mut size, mut halvings) = (0.0, 1.0, 0);
        let mut iterations = 0;
        while done < 1.0 {
            // Powers of two add exactly, so the last part is exactly 1.
            let next = done + size;
            match self.attempt(&goal(next), &mut iterations) {
                Ok(()) => {
                    done = next;
                    // Doubles only where the larger step still ends on its own grid.
                    let doubled = 2.0 * size;
                    if halvings > 0 && done % doubled == 0.0 {
                        size = doubled;
                        halvings -= 1;
                    }
                }
                Err(error) if !recoverable(&error) => return Err(error),
                Err(error) if halvings == MAX_HALVINGS => {
                    // No equilibrium nearby: looks for the closest one farther ahead.
                    let mut gap = 2.0 * size;
                    let landed = loop {
                        let next = (done + gap).min(1.0);
                        match self.attempt(&goal(next), &mut iterations) {
                            Ok(()) => break Some(next),
                            Err(error) if !recoverable(&error) => return Err(error),
                            Err(_) if next == 1.0 => break None,
                            Err(_) => gap *= 2.0,
                        }
                    };
                    let Some(next) = landed else {
                        return Ok((done, iterations, Some(error)));
                    };
                    done = next;
                }
                Err(_) => {
                    size *= 0.5;
                    halvings += 1;
                }
            }
        }
        Ok((done, iterations, None))
    }

    /// Tries every way of solving a goal until one converges.
    fn attempt(&mut self, goal: &Goal, iterations: &mut u32) -> EResult<()> {
        let mut outcome = Ok(());
        for attempt in ATTEMPTS {
            outcome = self.equilibrate(goal, attempt, iterations);
            if !outcome.as_ref().is_err_and(recoverable) {
                break;
            }
        }
        outcome
    }

    /// One Newton solution from the accepted state, accepted only if it converges.
    fn equilibrate(&mut self, goal: &Goal, attempt: Attempt, iterations: &mut u32) -> EResult<()> {
        let mut u = self.system.linear.accepted_displacement().to_vec();
        let mut factor = self.load_factor;
        if let (true, Some(target), Some((before, load_factor))) =
            (attempt.ahead, goal.control, &self.before)
        {
            let now = along(&u, &self.control);
            let ratio = (target - now) / (now - along(before, &self.control));
            if ratio > 0.0 && ratio.is_finite() {
                for (u, before) in u.iter_mut().zip(before) {
                    *u += ratio * (*u - before);
                }
                factor += ratio * (factor - load_factor);
                impose(&mut u, &self.control, target);
            }
        }
        // Span loads change the interior of an element, so its force depends on λ.
        let rate = &self.options.lateral;
        let cases = |factor: Real| {
            let gravity = self.options.gravity.iter();
            let mut out: Vec<_> = gravity
                .map(|(case, f)| (case.clone(), f * goal.part))
                .collect();
            let lateral = self.options.lateral.iter();
            out.extend(lateral.map(|(case, f)| (case.clone(), f * factor)));
            out
        };
        let mut evaluation = self.system.evaluate(&u, &cases(factor), rate, self.check)?;
        let (mut residual, _) = self.residual(goal, factor, &evaluation)?;
        let mut imposes = true;
        let mut secants = self.system.symmetrized().then(Secants::default);
        let mut softening = Softening::of(self.system, attempt.steady);
        let patience = match softening.is_some() && attempt.steady && attempt.search {
            true => PATIENCE,
            false => 1,
        };
        for _ in 0..self.options.max_iterations.saturating_mul(patience) {
            (self.check)()?;
            *iterations = iterations.saturating_add(1);
            let pattern = free_residual(self.system, &self.lateral, &evaluation.rate)?;
            if softening.as_ref().is_some_and(Softening::steady) {
                let (states, tangents) = (&evaluation.states, &mut evaluation.tangents);
                self.system
                    .steady_tangents(&u, &cases(factor), states, tangents)?;
            }
            let tangent = self.system.tangent(&evaluation)?;
            let linear = &mut self.system.linear;
            let (mut change, mut correction) = if let Some(target) = goal.control {
                let missing = target - along(&u, &self.control);
                let plain = [residual.as_slice(), &pattern];
                let [mut from_residual, from_pattern] =
                    match linear.solve_corrections_with_check(&tangent, plain, self.check) {
                        Err(error) if error.code == "ENG-E-0006" => {
                            let (tangent, spring) = held(&tangent, &self.control)?;
                            let mut pulled = residual.clone();
                            for (i, weight) in &self.control {
                                pulled[*i] += spring * weight * missing;
                            }
                            let pulled = [pulled.as_slice(), &pattern];
                            linear.solve_corrections_with_check(&tangent, pulled, self.check)?
                        }
                        other => other?,
                    };
                let change = (missing - along(&from_residual, &self.control))
                    / along(&from_pattern, &self.control);
                if !change.is_finite() {
                    return Err(EngineError::new(
                        "ENG-E-0006",
                        "Pushover: the lateral pattern does not move the control DOF.",
                    ));
                }
                for (a, b) in from_residual.iter_mut().zip(from_pattern) {
                    *a += change * b;
                }
                (change, from_residual)
            } else {
                let correction =
                    linear.solve_correction_with_check(&tangent, &residual, self.check)?;
                (0.0, correction)
            };
            if let Some(secants) = &mut secants {
                // λ goes last, without work, and its forces are part of what is balanced.
                let forces = residual.iter().zip(&pattern).map(|(r, p)| r + change * p);
                let balanced: Vec<_> = forces.chain([0.0]).collect();
                correction.push(change);
                correction = secants.improve(&correction, &balanced);
                change = correction.pop().unwrap_or_default();
            }
            let (from, start) = (u.clone(), factor);
            // Work of the unbalanced forces on the correction: positive while the energy of
            // the structure decreases along it.
            let size = work(&correction, &residual).abs();
            let (mut part, mut cuts) = (1.0, 0);
            let (mut low, mut high) = ((0.0, size), None);
            let scale = loop {
                for ((u, from), a) in u.iter_mut().zip(&from).zip(&correction) {
                    *u = from + part * a;
                }
                factor = start + part * change;
                if let Some(target) = goal.control {
                    // Removes the rounding of the sum: the control is imposed, not solved.
                    impose(&mut u, &self.control, target);
                }
                finite(&u)?;
                evaluation = self.system.evaluate(&u, &cases(factor), rate, self.check)?;
                let scale;
                (residual, scale) = self.residual(goal, factor, &evaluation)?;
                let after = work(&correction, &residual);
                let enough =
                    after.abs() <= 0.1 * size || (part == 1.0 && after.abs() <= 0.9 * size);
                // The first correction imposes the control displacement, so it is complete.
                if imposes || !attempt.search || enough || cuts == MAX_CUTS {
                    break scale;
                }
                if after < 0.0 {
                    high = Some((part, after));
                } else {
                    low = (part, after);
                }
                part = match high {
                    // Zero of the line between both, away from the ends.
                    Some((end, against)) => {
                        low.0 + (end - low.0) * (low.1 / (low.1 - against)).clamp(0.1, 0.9)
                    }
                    None => 2.0 * part,
                };
                cuts += 1;
            };
            if let Some(secants) = &mut secants {
                let moved = u.iter().zip(&from).map(|(a, b)| a - b);
                secants.moved(moved.chain([factor - start]).collect());
            }
            imposes = false;
            if magnitude(&residual) <= self.options.tolerance * scale {
                (self.check)()?;
                let accepted = self.system.linear.accepted_displacement().to_vec();
                self.before = goal.control.map(|_| (accepted, self.load_factor));
                self.system.linear.accept(&u)?;
                self.system.accepted_states = evaluation.states;
                self.load_factor = factor;
                return Ok(());
            }
            let left = magnitude(&residual) / scale;
            if softening.as_mut().is_some_and(|s| s.learn(left)) && !attempt.steady {
                // The next attempt starts again with the steady stiffness.
                break;
            }
        }
        Err(EngineError::new(
            "ENG-E-0007",
            format!(
                "Pushover: no equilibrium in {} iterations.",
                self.options.max_iterations
            ),
        ))
    }

    /// Residual at the free DOFs, and the greatest internal or constant force. Internal
    /// forces include those at the supports, so the scale is not zero under pure sway.
    fn residual(
        &self,
        goal: &Goal,
        factor: Real,
        evaluation: &Evaluation,
    ) -> EResult<(Vec<Real>, Real)> {
        let lateral = self.lateral.iter().map(|f| factor * f);
        let constant: Vec<Real> = self.gravity.iter().map(|f| f * goal.part).collect();
        let force: Vec<Real> = constant.iter().zip(lateral).map(|(c, l)| c + l).collect();
        let residual = free_residual(self.system, &force, &evaluation.internal)?;
        let scale = magnitude(&evaluation.internal).max(magnitude(&constant));
        Ok((residual, scale))
    }
}

/// The tangent with a spring at the control DOF, and its stiffness. The spring pulls towards the
/// target, so it does not change the solution, where its force is zero. Without it a mechanism
/// that keeps its force, as with perfect plasticity, would have a singular tangent.
fn held(tangent: &SymMatrix, control: &[(usize, Real)]) -> EResult<(SymMatrix, Real)> {
    let Some(lower) = tangent.lower() else {
        return Ok((tangent.clone(), 0.0));
    };
    let place = |row: usize, col: usize| {
        let mut own = lower.row_offsets()[row]..lower.row_offsets()[row + 1];
        own.find(|&i| lower.column_indices()[i] == col)
    };
    let mut values = lower.values().to_vec();
    let mut spring: Real = 0.0;
    for (i, _) in control {
        let Some(at) = place(*i, *i) else {
            return Ok((tangent.clone(), 0.0));
        };
        spring = spring.max(values[at].abs());
    }
    for (n, (i, a)) in control.iter().enumerate() {
        for (j, b) in &control[..=n] {
            if let Some(at) = place(*i.max(j), *i.min(j)) {
                values[at] += spring * a * b;
            }
        }
    }
    Ok((SymMatrix::from_lower(lower.with_values(values)?)?, spring))
}

/// Free displacements that make up a control, with their weights.
fn controlled<B: LinAlgBackend>(
    system: &NewtonSystem<B>,
    control: &[(DofIndex, Real)],
) -> EResult<Vec<(usize, Real)>> {
    let constraints = system.linear.constraints();
    let still = constraints.expand(&vec![0.0; constraints.free_dofs().len()])?;
    let mut sum = std::collections::BTreeMap::new();
    for (dof, weight) in control {
        finite(&[*weight])?;
        for (free, share) in constraints.free_transformation_row(*dof)? {
            *sum.entry(free.0 as usize).or_insert(0.0) += weight * share;
        }
        if weight * still[dof.0 as usize] != 0.0 {
            return Err(EngineError::new(
                "ENG-E-0010",
                "Pushover: the control moves with an imposed displacement.",
            ));
        }
    }
    let most = sum.values().fold(0.0, |most: Real, w| most.max(w.abs()));
    if most == 0.0 {
        return Err(EngineError::new(
            "ENG-E-0010",
            "Pushover: the control DOF is not free.",
        ));
    }
    Ok(sum.into_iter().filter(|(_, w)| *w != 0.0).collect())
}

/// Displacement of a control.
fn along(u: &[Real], control: &[(usize, Real)]) -> Real {
    match control {
        [(i, weight)] => weight * u[*i],
        all => all.iter().map(|(i, weight)| weight * u[*i]).sum(),
    }
}

/// Puts the control exactly at its displacement.
fn impose(u: &mut [Real], control: &[(usize, Real)], target: Real) {
    if let [(i, weight)] = control {
        u[*i] = target / weight;
        return;
    }
    let missing = target - along(u, control);
    let size: Real = control.iter().map(|(_, w)| w * w).sum();
    for (i, weight) in control {
        u[*i] += weight * missing / size;
    }
}

fn work(correction: &[Real], residual: &[Real]) -> Real {
    correction.iter().zip(residual).map(|(u, r)| u * r).sum()
}

fn magnitude(values: &[Real]) -> Real {
    values.iter().fold(0.0, |greatest, v| greatest.max(v.abs()))
}

/// Failures of the numerical path, which a smaller step may avoid.
fn recoverable(error: &EngineError) -> bool {
    matches!(error.code, "ENG-E-0006" | "ENG-E-0007" | "ENG-E-0008")
}
