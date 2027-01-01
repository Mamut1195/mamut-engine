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
use super::energy_groups::{EnergyGroup, GroupEnergy, Ledger};
use super::excitation::{distinct, forces, Excitation, ExcitationHistory};
use super::fast_nonlinear::{heavy, Reduced};
use super::invalid;
use super::matrices::{combine, localized, lower, times, Matrices};
use super::modes::{dot, solve};
use super::ritz_error::{raise, settle, Pass, Places, RitzError};
use crate::finite;
use crate::newton::{Act, NewtonSystem};
use crate::secants::Secants;
use crate::softening::{Softening, PATIENCE as CRACKS};
use engine_contracts::{CaseRef, MassKind, Moving, SystemView};
use engine_core::math;
use engine_core::{EResult, EngineError, NodeId, Real};
use engine_linalg::{DMat, LinAlgBackend, SparseMatrix, SymFactorization, SymMatrix};
use engine_loads::mass::rigid_translation;

/// Greatest [`NonlinearHistoryResults::ritz_residual`] of the vectors that measure the error of
/// others. It is not an error: accelerations can have one 100 times greater.
pub const MAX_RITZ_RESIDUAL: Real = 2e-3;
/// Halvings of one step before the analysis ends.
pub const MAX_HALVINGS: u32 = 10;
/// Iterations without a smaller unbalanced force before halving a step.
const PATIENCE: u32 = 5;
/// Iterations up to which the next step doubles again.
const EASY: usize = 4;
/// The same where cracks open and close: their steps are never so short.
const EASY_CRACKS: usize = 12;
/// Changes of length of one correction.
const MAX_CUTS: u32 = 4;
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
    /// Fast nonlinear analysis: the motion is a sum of this number of Ritz vectors, or of all
    /// that there are if they are fewer. For structures where only a few elements, such as
    /// isolators, are not linear.
    pub ritz_vectors: Option<usize>,
    /// The same with as many vectors as it needs for the measured error to be up to this one.
    /// Not with [`Self::ritz_vectors`].
    pub ritz_tolerance: Option<Real>,
    /// Groups whose energy is counted apart. Without them that of the hinges is not either.
    pub energy_groups: Option<Vec<EnergyGroup>>,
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
    /// The same instants of each of [`NonlinearHistoryOptions::energy_groups`].
    pub energy_groups: Vec<GroupEnergy>,
    /// Plastic work of every hinge in those instants, J; empty without groups.
    pub hinge_energy: Vec<Real>,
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
    /// With [`NonlinearHistoryOptions::ritz_vectors`], the motion that the vectors leave out over
    /// the motion that they give: the greatest of each in the instants read, as the square root
    /// of its strain energy with the stiffness after gravity. What is left out is what the
    /// unbalanced forces of the whole structure would move it statically.
    pub ritz_residual: Option<Real>,
    /// Vectors of the fast nonlinear analysis, and its error against more of them.
    pub ritz_error: Option<(usize, RitzError)>,
    /// Why the response ends before the last step.
    pub stopped: Option<EngineError>,
}

/// Nonlinear direct integration.
pub struct NonlinearHistory;

/// Matrices of the motion, and the forces that they need.
pub(super) struct Motion {
    pub mass: SparseMatrix,
    pub viscous: SparseMatrix,
    /// `2ζω` and `M φ`.
    pub modes: Vec<(Real, Vec<Real>)>,
    /// With their exponents.
    pub dampers: Vec<(Real, Elongation)>,
    /// Part of `viscous` of each group of energy, if it has any.
    pub groups: Vec<Option<SparseMatrix>>,
}

impl Motion {
    /// Force of the damping.
    pub fn damping(&self, v: &[Real]) -> EResult<Vec<Real>> {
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
pub(super) fn power(coefficient: Real, exponent: Real, velocity: Real) -> [Real; 2] {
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
pub(super) struct State {
    pub u: Vec<Real>,
    pub v: Vec<Real>,
    pub a: Vec<Real>,
    /// Forces of the elements, of the damping, and of the loads.
    pub elements: Vec<Real>,
    pub damping: Vec<Real>,
    pub load: Vec<Real>,
}

/// What the elements do at some displacements.
pub(super) struct Forces {
    pub elements: Vec<Real>,
    /// What the damping of the elements has besides that of [`Motion`].
    pub damping: Vec<Real>,
    pub tangents: Vec<DMat>,
    pub states: Vec<Vec<Real>>,
    pub acts: Vec<Act>,
}

/// Coordinates of the motion: every free displacement, or those of a few shapes.
pub(super) trait Space<B: LinAlgBackend> {
    /// From the accepted history, with the velocities of `moving` in the same coordinates.
    fn evaluate(
        &mut self,
        u: &[Real],
        cases: &[(CaseRef, Real)],
        moving: &Moving<'_>,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Forces>;

    /// Changes the tangents of the elements that soften for their steady stiffness, if the
    /// coordinates allow it.
    fn steady(&self, _u: &[Real], _cases: &[(CaseRef, Real)], _forces: &mut Forces) -> EResult<()> {
        Ok(())
    }

    /// Factorizes `K + m·M + c·C`, with the dampers of the motion and their `slopes` in C.
    fn factorize(
        &mut self,
        motion: &Motion,
        factors: [Real; 2],
        slopes: &[Real],
        tangents: &[DMat],
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Box<dyn SymFactorization>>;

    fn accept(&mut self, u: &[Real], states: Vec<Vec<Real>>) -> EResult<()>;

    /// The accepted state over the free displacements, where it leaves the system.
    fn whole(
        &mut self,
        state: &State,
        cases: &[(CaseRef, Real)],
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<State>;

    /// Twice the strain energy of what the coordinates leave out of a state from
    /// [`Self::whole`], and of its motion `u` in the coordinates. `None` if they leave nothing.
    fn unrepresented(
        &self,
        _whole: &State,
        _u: &[Real],
        _check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Option<[Real; 2]>> {
        Ok(None)
    }

    fn system(&self) -> &NewtonSystem<B>;
}

/// Every free displacement.
struct Whole<'a, B> {
    system: &'a mut NewtonSystem<B>,
    /// Mass and damping over the pattern of the tangent.
    wide: [SparseMatrix; 2],
    /// Places and values in that pattern of each damper, with a unit coefficient.
    places: Vec<Vec<(usize, Real)>>,
}

impl<'a, B: LinAlgBackend> Whole<'a, B> {
    fn new(system: &'a mut NewtonSystem<B>, motion: &Motion) -> EResult<Self> {
        let constraints = system.linear.constraints();
        let n = motion.mass.rows();
        // Linear dampers work in the matrix too, but their force is a result of its own.
        let units = motion.dampers.iter().map(|(_, damper)| {
            let one = Elongation {
                coefficient: 1.0,
                terms: damper.terms.clone(),
            };
            localized(constraints, n, &[], &[one])
        });
        let units = units.collect::<EResult<Vec<_>>>()?;
        let mut all: Vec<_> = vec![(1.0, &motion.mass), (1.0, &motion.viscous)];
        all.extend(units.iter().map(|m| (1.0, m)));
        let plan = &mut system.plan;
        plan.widen(&combine(&all)?)?;
        let wide = [plan.widen(&motion.mass)?, plan.widen(&motion.viscous)?];
        let mut places = Vec::with_capacity(units.len());
        for unit in &units {
            let unit = plan.widen(unit)?;
            let values = unit.values().iter().copied().enumerate();
            places.push(values.filter(|(_, v)| *v != 0.0).collect());
        }
        Ok(Self {
            system,
            wide,
            places,
        })
    }
}

impl<B: LinAlgBackend> Space<B> for Whole<'_, B> {
    fn evaluate(
        &mut self,
        u: &[Real],
        cases: &[(CaseRef, Real)],
        moving: &Moving<'_>,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Forces> {
        let found = self.system.evaluate_moving(u, cases, moving, check)?;
        let constraints = self.system.linear.constraints();
        Ok(Forces {
            elements: constraints.project_force(&found.internal)?,
            damping: constraints.project_force(&found.rate)?,
            tangents: found.tangents,
            states: found.states,
            acts: found.acts,
        })
    }

    fn steady(&self, u: &[Real], cases: &[(CaseRef, Real)], forces: &mut Forces) -> EResult<()> {
        self.system
            .steady_tangents(u, cases, &forces.states, &mut forces.tangents)
    }

    fn factorize(
        &mut self,
        _: &Motion,
        [m, c]: [Real; 2],
        slopes: &[Real],
        tangents: &[DMat],
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Box<dyn SymFactorization>> {
        let [mass, viscous] = &self.wide;
        let pairs = mass.values().iter().zip(viscous.values());
        let mut extra: Vec<_> = pairs.map(|(a, b)| m * a + c * b).collect();
        for (slope, places) in slopes.iter().zip(&self.places) {
            for &(at, value) in places {
                extra[at] += c * slope * value;
            }
        }
        let extra = mass.with_values(extra)?;
        let matrix: SymMatrix = self
            .system
            .plan
            .assemble(1.0, Some(&extra), tangents.iter())?;
        self.system.linear.factorize_tangent(&matrix, check)
    }

    fn accept(&mut self, u: &[Real], states: Vec<Vec<Real>>) -> EResult<()> {
        self.system.linear.accept(u)?;
        self.system.accepted_states = states;
        Ok(())
    }

    fn whole(
        &mut self,
        state: &State,
        _: &[(CaseRef, Real)],
        _: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<State> {
        Ok(state.clone())
    }

    fn system(&self) -> &NewtonSystem<B> {
        self.system
    }
}

/// Loads at an instant, over the free displacements, and their cases.
struct Load {
    force: Vec<Real>,
    cases: Vec<(CaseRef, Real)>,
}

/// The equations over some coordinates: what acts, and the first instant.
struct Course<'a> {
    options: &'a NonlinearHistoryOptions,
    sources: &'a [Excitation],
    /// By source, in every step.
    samples: &'a [Vec<Real>],
    /// Force of gravity, and of each unit source.
    constant: Vec<Real>,
    units: Vec<Vec<Real>>,
    u: Vec<Real>,
    a: Vec<Real>,
    elements: Vec<Real>,
}

impl<'a> Course<'a> {
    /// The same over the vectors.
    fn over<B: LinAlgBackend>(&self, space: &Reduced<'_, B>) -> Self {
        Self {
            constant: space.project(&self.constant),
            units: self.units.iter().map(|f| space.project(f)).collect(),
            u: vec![0.0; space.len()],
            a: space.coordinates(&self.a),
            elements: space.project(&self.elements),
            ..*self
        }
    }

    fn load(&self, i: usize) -> Load {
        let mut force = self.constant.clone();
        let mut cases = self.options.gravity.clone();
        for ((source, unit), series) in self.sources.iter().zip(&self.units).zip(self.samples) {
            if let Excitation::Case(case) = source {
                cases.push((case.clone(), series[i]));
            }
            for (sum, f) in force.iter_mut().zip(unit) {
                *sum += series[i] * f;
            }
        }
        Load { force, cases }
    }

    /// Value of each source.
    fn ground(&self, i: usize) -> Vec<Real> {
        self.samples.iter().map(|series| series[i]).collect()
    }

    /// The integration and its first state, with the loads there.
    fn begin<'s, B: LinAlgBackend>(
        &self,
        space: &'s mut (dyn Space<B> + 's),
        motion: Motion,
    ) -> EResult<(Run<'s, B>, State, Load)> {
        let before = self.load(0);
        let still = vec![0.0; self.u.len()];
        let state = State {
            u: self.u.clone(),
            v: still.clone(),
            a: self.a.clone(),
            elements: self.elements.clone(),
            damping: still,
            load: before.force.clone(),
        };
        let run = Run {
            space,
            motion,
            parameters: self.options.rule.parameters()?,
            tolerance: self.options.tolerance,
            max_iterations: self.options.max_iterations,
            scale: greatest(&state.elements).max(greatest(&state.load)),
            kept: None,
            ledger: None,
            given: 0.0,
            halvings: 0,
            iterations: 0,
            factorizations: 0,
        };
        Ok((run, state, before))
    }

    /// Integrates only for what [`settle`] compares.
    fn pass<B: LinAlgBackend>(
        &self,
        space: &mut Reduced<'_, B>,
        rigid: &[Vec<Real>; 3],
        places: &Places<'_>,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Pass> {
        let motion = space.motion()?;
        let own = self.over(space);
        let mut found = Pass::default();
        let mut energies: [Real; 2] = [0.0; 2];
        {
            let (mut run, mut state, mut before) = own.begin(space, motion)?;
            let substeps = self.options.substeps;
            let h = self.options.time_step / substeps as Real;
            let mut total = EnergyBalance::default();
            for i in 0..=(self.options.steps - 1) * substeps {
                if i > 0 {
                    let next = own.load(i);
                    let (end, _) =
                        run.advance(&mut state, [&before, &next], h, &mut total, check)?;
                    if end.is_some() {
                        break;
                    }
                    before = next;
                }
                if i % substeps != 0 {
                    continue;
                }
                let mut whole = run.space.whole(&state, &before.cases, check)?;
                if let Some(left) = run.space.unrepresented(&whole, &state.u, check)? {
                    (0..2).for_each(|k| energies[k] = energies[k].max(left[k]));
                }
                found.base_force.push(std::array::from_fn(|axis| {
                    dot(&rigid[axis], &whole.elements)
                }));
                whole.u.iter_mut().zip(&self.u).for_each(|(u, s)| *u -= s);
                raise(&mut found.peaks[0], &places.displacements(&whole.u));
                let accelerations = places.accelerations(&whole.a, &own.ground(i));
                raise(&mut found.peaks[1], &accelerations);
                found.motion.push([state.u.clone(), state.a.clone()]);
            }
        }
        found.residual = residual(energies);
        found.complete = found.motion.len() == self.options.steps;
        space.restart()?;
        Ok(found)
    }
}

/// [`NonlinearHistoryResults::ritz_residual`].
fn residual([left, moved]: [Real; 2]) -> Real {
    if moved > 0.0 {
        math::sqrt(left / moved)
    } else {
        0.0
    }
}

/// Factorization that lasts while the stiffness does not change.
struct Kept {
    step: Real,
    tangents: Vec<DMat>,
    slopes: Vec<Real>,
    factor: Box<dyn SymFactorization>,
}

struct Run<'a, B> {
    space: &'a mut (dyn Space<B> + 'a),
    motion: Motion,
    parameters: [Real; 3],
    tolerance: Real,
    max_iterations: u32,
    /// Greatest force of the whole history: a structure almost at rest has nothing to compare.
    scale: Real,
    kept: Option<Kept>,
    ledger: Option<Ledger<'a>>,
    /// Work that the damping of the elements gave their hinges in the last step: of `strain`.
    given: Real,
    /// Of the last step: the next one starts with them.
    halvings: u32,
    iterations: usize,
    factorizations: usize,
}

/// Sees an instant, and gives a reason if the response ends before it.
pub type Reader<'a, B> =
    dyn FnMut(&NewtonSystem<B>, &Instant<'_>) -> EResult<Option<EngineError>> + 'a;

impl NonlinearHistory {
    /// Public method identifier.
    pub const KIND: &'static str = "timeHistory.nonlinear";

    /// Applies gravity from the accepted state of `system`, and integrates from rest. `record`
    /// sees every instant, from t = 0. If it gives a reason to stop, the response ends with that
    /// reason at the instant before, and the one that it saw is not in the results.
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
        record: &mut Reader<'_, B>,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<NonlinearHistoryResults> {
        check()?;
        options.rule.parameters()?;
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
        let fast = options.ritz_vectors.is_some() || options.ritz_tolerance.is_some();
        if options
            .ritz_tolerance
            .is_some_and(|t| !(t > 0.0 && t < 1.0))
            || options.ritz_vectors.is_some() && options.ritz_tolerance.is_some()
        {
            return Err(invalid(
                "the fast analysis takes a number of Ritz vectors, or a tolerance between 0 and 1 to choose it.",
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
        let mut motion = motion(system, options, check)?;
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

        // From rest, with what acts suddenly at the start.
        let u = system.linear.accepted_displacement().to_vec();
        let mut cases = options.gravity.clone();
        for (source, series) in sources.iter().zip(&samples) {
            if let Excitation::Case(case) = source {
                cases.push((case.clone(), series[0]));
            }
        }
        let evaluation = system.evaluate(&u, &cases, &[], check)?;
        let elements = system
            .linear
            .constraints()
            .project_force(&evaluation.internal)?;
        let n = u.len();
        let mut a = vec![0.0; n];
        let mut sudden = vec![0.0; n];
        for (unit, series) in reduced.iter().zip(&samples) {
            for (sum, f) in sudden.iter_mut().zip(unit) {
                *sum += series[0] * f;
            }
        }
        if sudden.iter().any(|f| *f != 0.0) {
            let matrices = Matrices {
                stiffness: lower(&system.tangent(&evaluation)?)?,
                mass: motion.mass.clone(),
            };
            let (mut moved, mut still) = (vec![0.0; n], vec![0.0; n]);
            a = start(
                &mut system.linear,
                &matrices,
                &motion.viscous,
                &sudden,
                [&mut moved, &mut still],
                check,
            )?;
        }
        let mut course = Course {
            options,
            sources: &sources,
            samples: &samples,
            constant,
            units: reduced,
            u,
            a,
            elements,
        };
        let acts = evaluation.acts;
        let mut ritz_error = None;
        let (mut every, mut few);
        let space: &mut dyn Space<B> = if fast {
            let free = system.linear.constraints().free_dofs();
            let along = |k: usize| rigid.iter().any(|unit| unit[k] != 0.0);
            let grounds = sources_force.iter().map(|f| match &f.ground {
                Some(all) => free.iter().map(|i| all[i.0 as usize]).collect(),
                None => vec![0.0; n],
            });
            let massive = heavy(&motion.mass);
            let places = Places::new(&massive, along, grounds.collect(), &observed);
            few = Reduced::new(system, motion, &course.units, options.ritz_vectors, check)?;
            let error = settle(
                &mut few,
                &places,
                options.ritz_tolerance,
                &mut |space, check| course.pass(space, &rigid, &places, check),
                check,
            )?;
            ritz_error = Some((few.len(), error));
            course = course.over(&few);
            motion = few.motion()?;
            &mut few
        } else {
            every = Whole::new(system, &motion)?;
            &mut every
        };
        let dampers = motion.dampers.len();
        let (mut run, mut state, mut before) = course.begin(space, motion)?;
        if let Some(groups) = &options.energy_groups {
            let linear = &run.space.system().linear;
            run.ledger = Some(Ledger::new(groups, acts, dampers, linear)?);
        }
        let mut out = NonlinearHistoryResults {
            energy: Vec::with_capacity(options.steps),
            energy_groups: Vec::new(),
            hinge_energy: Vec::new(),
            base_force: Vec::with_capacity(options.steps),
            damper_forces: vec![Vec::with_capacity(options.steps); dampers],
            motion: observed
                .iter()
                .map(|o| (o.node, [Vec::new(), Vec::new(), Vec::new()]))
                .collect(),
            iterations: 0,
            factorizations: 0,
            halved: 0,
            ritz_residual: None,
            ritz_error,
            stopped: None,
        };
        let mut total = EnergyBalance::default();
        let mut energies: Option<[Real; 2]> = None;
        for i in 0..count {
            if i > 0 {
                let next = course.load(i);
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
            let whole = run.space.whole(&state, &before.cases, check)?;
            let left = run.space.unrepresented(&whole, &state.u, check)?;
            let base_force = std::array::from_fn(|axis| dot(&rigid[axis], &whole.elements));
            let system = run.space.system();
            let stop = record(
                system,
                &Instant {
                    index: i / options.substeps,
                    base_force,
                    free_displacements: &whole.u,
                    element_states: &system.accepted_states,
                    cases: &before.cases,
                },
            )?;
            if stop.is_some() {
                out.stopped = stop;
                break;
            }
            if let Some(found) = left {
                finite(&found)?;
                let most = energies.get_or_insert([0.0; 2]);
                (0..2).for_each(|k| most[k] = most[k].max(found[k]));
            }
            if let Some(ledger) = &mut run.ledger {
                ledger.read(&whole.u, &run.space.system().linear)?;
            }
            out.energy.push(total);
            out.base_force.push(base_force);
            for (forces, (exponent, damper)) in
                out.damper_forces.iter_mut().zip(&run.motion.dampers)
            {
                forces.push(power(damper.coefficient, *exponent, damper.of(&state.v))[0]);
            }
            let ground = course.ground(i);
            for (o, (_, motion)) in observed.iter().zip(&mut out.motion) {
                keep(o, motion, &whole, &ground);
            }
        }
        if let Some(ledger) = run.ledger {
            (out.energy_groups, out.hinge_energy) = ledger.finish();
        }
        out.ritz_residual = energies.map(residual);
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
    let groups = options.energy_groups.iter().flatten().map(|group| {
        let own = (!group.damping.is_empty())
            .then(|| localized(constraints, u.len(), &group.damping, &[]));
        own.transpose()
    });
    let groups = groups.collect::<EResult<_>>()?;
    Ok(Motion {
        groups,
        mass: matrices.mass,
        viscous,
        modes,
        dampers,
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
        let few = match self.space.system().softens() {
            true => EASY_CRACKS,
            false => EASY,
        };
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
                    total.strain += self.given;
                    total.damped -= self.given;
                    *state = after;
                    done = next;
                    let easy = self.iterations - before <= few;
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
        let system = self.space.system();
        let mut softening = Softening::of(system, false);
        // Mixing iterations with different cracks makes them worse.
        let mixes = softening.is_none() || system.symmetrized();
        let mut secants = mixes.then(Secants::default);
        let most = match softening.is_some() {
            true => self.max_iterations.saturating_mul(CRACKS),
            false => self.max_iterations,
        };
        let mut best = (0, Real::INFINITY);
        let mut again = false;
        for iteration in 0..=most {
            if greatest(&left) <= self.tolerance * scale.max(self.scale) {
                self.scale = self.scale.max(scale);
                let hinges = self.space.system().hinge_work(&evaluation.states)?;
                self.given = hinges.iter().map(|[_, damped]| damped).sum();
                if let Some(ledger) = &mut self.ledger {
                    ledger.add(&self.motion, [from, &now], evaluation.acts, &hinges)?;
                }
                self.space.accept(&now.u, evaluation.states)?;
                return Ok(now);
            }
            let size = greatest(&left) / scale.max(self.scale);
            if size < best.1 {
                best = (iteration, size);
            }
            // While cracks open the unbalanced force goes up and down.
            let stuck = iteration >= best.0 + PATIENCE && self.halvings < MAX_HALVINGS;
            if iteration == most || stuck && softening.is_none() {
                break;
            }
            check()?;
            self.iterations += 1;
            let failed = softening.as_mut().is_some_and(|s| s.learn(size));
            if failed && !again {
                again = true;
                softening = Softening::of(self.space.system(), true);
                secants = secants.map(|_| Secants::default());
                best = (iteration, Real::INFINITY);
                a = from.a.clone();
                (now, evaluation, left, _) =
                    self.motion_at(&ahead, &faster, &kept, &a, goal, h, check)?;
            }
            if let Some(softening) = &mut softening {
                if softening.steady() {
                    self.space.steady(&now.u, &goal.cases, &mut evaluation)?;
                }
            }
            let plain = self.solve(&now, evaluation, &left, h, check)?;
            let correction = match &mut secants {
                Some(secants) => secants.improve(&plain, &left),
                None => plain,
            };
            let work = dot(&left, &correction);
            let first = a.clone();
            let mut part = 1.0;
            let mut cuts = 0;
            loop {
                for ((a, first), c) in a.iter_mut().zip(&first).zip(&correction) {
                    *a = first + part * c / (beta * h * h);
                }
                match self.motion_at(&ahead, &faster, &kept, &a, goal, h, check) {
                    Ok(found) => (now, evaluation, left, scale) = found,
                    // So far that an element has no answer.
                    Err(error) if error.code == "ENG-E-0007" && cuts < MAX_CUTS => {
                        part *= 0.5;
                        cuts += 1;
                        continue;
                    }
                    Err(error) => return Err(error),
                }
                let after = dot(&left, &correction);
                // Overshoots: the unbalanced force now opposes the correction as much as it
                // drove it.
                if after * work.signum() >= -0.9 * work.abs() || cuts == MAX_CUTS {
                    break;
                }
                part *= (work / (work - after)).clamp(0.1, 0.9);
                cuts += 1;
            }
            if let Some(secants) = &mut secants {
                secants.moved(correction.iter().map(|c| part * c).collect());
            }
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
    ) -> EResult<(State, Forces, Vec<Real>, Real)> {
        let [alpha, beta, gamma] = self.parameters;
        let n = a.len();
        let u: Vec<_> = (0..n).map(|k| ahead[k] + beta * h * h * a[k]).collect();
        let v: Vec<_> = (0..n).map(|k| faster[k] + gamma * h * a[k]).collect();
        finite(&u)?;
        let moving = Moving {
            velocity: &v,
            step: h,
            rate: gamma / (beta * h),
        };
        let mut evaluation = self.space.evaluate(&u, &goal.cases, &moving, check)?;
        let elements = std::mem::take(&mut evaluation.elements);
        let mut damping = self.motion.damping(&v)?;
        let own = damping.iter_mut().zip(&evaluation.damping);
        own.for_each(|(sum, d)| *sum += d);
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
        evaluation: Forces,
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
            let factors = [1.0 / (beta * h * h * (1.0 + alpha)), gamma / (beta * h)];
            let tangents = evaluation.tangents;
            self.factorizations += 1;
            self.kept = Some(Kept {
                step: h,
                factor: self
                    .space
                    .factorize(&self.motion, factors, &slopes, &tangents, check)?,
                slopes,
                tangents,
            });
        }
        let factor = self.kept.as_ref().map(|k| k.factor.as_ref());
        let factor = factor.ok_or_else(|| invalid("missing factorization."))?;
        Ok(solve(factor, &[left.to_vec()], check)?.swap_remove(0))
    }
}

fn greatest(values: &[Real]) -> Real {
    values.iter().fold(0.0, |most, v| most.max(v.abs()))
}
