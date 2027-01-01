//! `static.newton`: full Newton with explicit absolute load factors.
//!
//! K_total = K_lineal + Σ K_elemento(u, historia_aceptada). Variable elements
//! are additional contributions and must NOT also be included in K_lineal.
//! Each evaluation uses total u (including constant prescribed displacements) and the history
//! of the last accepted step. trial_state is committed only upon convergence.
//! There is no bisection, regularization, or retry. Corrections are complete unless
//! [`NewtonOptions::shorten`] asks to cut the ones that overshoot, or an element softens.
//!
//! R = λ F − F_int is measured AFTER applying each correction. Δu is the last
//! applied correction and energy is |ΔuᵀR| with that updated residual.
//! All active tolerances must be met. With force alone, a linear system
//! converges in one correction; also requiring a small correction
//! may require another iteration. SI scales are explicit, constant, and
//! positive; mixed force/moment and translation/rotation norms are
//! numerical indicators, not physical invariants under changes of units.
//!
//! Example: bilinear spring to ground, 16 N, final u = 0.4 m.
//! ```
//! use engine_analysis::newton::{NewtonElement, NewtonOptions, NewtonSystem, StaticNewton};
//! use engine_assembly::LinearSystem;
//! use engine_contracts::{CaseRef, ElementCtx, ElementParams, Status};
//! use engine_core::{Dim, Dof, DofIndex, NodeId};
//! use engine_elements_spring::{NonlinearSpring, SpringAxes, SpringConnection};
//! use engine_laws::uniaxial::{MultilinearElastic, MultilinearMode};
//! use engine_linalg::ReferenceBackend;
//! use engine_model::{DofValue, LoadCase, Model, NodalLoad, Node};
//! use std::sync::Arc;
//! let mut model = Model::new();
//! let mut node = Node::new(NodeId(1), Dim::D2, [0.0; 3]);
//! node.dofs = vec![Dof::Ux];
//! model.nodes.push(node);
//! model.cases.push(LoadCase { name: "P".into(), loads: vec![NodalLoad {
//!     node: NodeId(1), values: vec![DofValue { dof: Dof::Ux, value: 16.0 }],
//! }] });
//! let law = MultilinearElastic::new(
//!     vec![(0.0, 0.0), (0.1, 10.0), (0.5, 18.0)], MultilinearMode::Both,
//! )?;
//! let spring = NonlinearSpring::new(Dim::D2, SpringConnection::Ground,
//!     Arc::new(law), &[Dof::Ux], SpringAxes::Global)?;
//! let params = ElementParams::default();
//! let ctx = ElementCtx { dim: Dim::D2, coords: &[[0.0; 3]], params: &params };
//! let element = NewtonElement::new(Box::new(spring), vec![DofIndex(0)], &ctx)?;
//! let linear = LinearSystem::from_model(ReferenceBackend, &model, &[], &[])?;
//! let mut system = NewtonSystem::new(linear, vec![element])?;
//! let result = StaticNewton::run(&mut system, &CaseRef("P".into()),
//!     &[0.25, 0.5, 1.0], NewtonOptions::default())?;
//! assert_eq!(result.status, Status::Completed);
//! assert!((result.free_displacements[0] - 0.4).abs() < 1e-12);
//! # Ok::<(), engine_core::EngineError>(())
//! ```

use crate::finite;
use crate::secants::Secants;
use crate::softening::Softening;
use engine_assembly::{
    assemble::{accumulate, assemble_vector},
    LinearSystem, TangentPlan,
};
use engine_contracts::{
    CaseRef, Element, ElementCtx, ElementParams, ElementResponse, MemberLoad, Moving, Status,
    SystemView,
};
use engine_core::{ContractId, Dim, DofIndex, EResult, EngineError, Real};
use engine_linalg::{DMat, LinAlgBackend, SymMatrix};
use std::sync::Arc;

/// Times that one correction is shortened.
const MAX_CUTS: u32 = 6;

fn invalid(message: &str) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

/// Variable element with owned context and global element indices.
/// Order is node then dofs_per_node; checked against the map when joined.
pub struct NewtonElement {
    element: Arc<dyn Element>,
    location: Vec<DofIndex>,
    dim: Dim,
    coords: Vec<[Real; 3]>,
    params: ElementParams,
    loads: Vec<(CaseRef, Vec<MemberLoad>)>,
}

impl NewtonElement {
    /// Copies the SI context and retains the pure element, without evaluating or accepting.
    /// ENG-E-0010 for empty contract/sizes; ENG-E-0008 for nonfinite coordinates.
    pub fn new(
        element: Box<dyn Element>,
        location: Vec<DofIndex>,
        ctx: &ElementCtx<'_>,
    ) -> EResult<Self> {
        Self::shared(Arc::from(element), location, ctx)
    }

    /// Like [`Self::new`], for an element the caller also keeps.
    pub fn shared(
        element: Arc<dyn Element>,
        location: Vec<DofIndex>,
        ctx: &ElementCtx<'_>,
    ) -> EResult<Self> {
        let width = element.dofs_per_node().len();
        if !element
            .contract()
            .is_compatible_with(&ContractId::new("element", 1, 0))
            || width == 0
            || element.n_nodes() == 0
            || element.n_nodes().checked_mul(width) != Some(location.len())
            || ctx.coords.len() != element.n_nodes()
        {
            return Err(invalid("Newton element: invalid contract or sizes."));
        }
        for xyz in ctx.coords {
            finite(xyz)?;
        }
        Ok(Self {
            element,
            location,
            dim: ctx.dim,
            coords: ctx.coords.to_vec(),
            params: ctx.params.clone(),
            loads: Vec::new(),
        })
    }

    /// Span loads of each case, for elements whose interior depends on them. Their
    /// equivalent nodal forces still go in the linear system.
    pub fn with_loads(mut self, loads: Vec<(CaseRef, Vec<MemberLoad>)>) -> Self {
        self.loads = loads;
        self
    }

    /// Loads of the element for a sum of cases with factors.
    fn acting(&self, cases: &[(CaseRef, Real)]) -> EResult<Vec<MemberLoad>> {
        let mut out = Vec::new();
        for (case, factor) in cases {
            for (_, loads) in self.loads.iter().filter(|(name, _)| name == case) {
                for load in loads {
                    out.push(load.scaled(*factor)?);
                }
            }
        }
        Ok(out)
    }

    fn ctx(&self) -> ElementCtx<'_> {
        ElementCtx {
            dim: self.dim,
            coords: &self.coords,
            params: &self.params,
        }
    }

    /// Response and derivative of its force along the loads of `rate`.
    fn respond(
        &self,
        u: &[Real],
        state: &[Real],
        cases: &[(CaseRef, Real)],
        rate: &[(CaseRef, Real)],
    ) -> EResult<(ElementResponse, Vec<Real>)> {
        self.checked(self.element.respond_loaded(
            &self.ctx(),
            u,
            state,
            &self.acting(cases)?,
            &self.acting(rate)?,
        )?)
    }

    fn checked(
        &self,
        (response, besides): (ElementResponse, Vec<Real>),
    ) -> EResult<(ElementResponse, Vec<Real>)> {
        if response.trial_state.len() != self.element.state_len() {
            return Err(invalid("Newton element: invalid trial history size."));
        }
        finite(&response.trial_state)?;
        finite(response.tangent.values())?;
        Ok((response, besides))
    }
}

/// System with constant linear contributions and additional variable elements.
/// Owns the history; evaluations never mutate it. Initial displacement
/// is the accepted LinearSystem displacement and initial history comes from each element.
pub struct NewtonSystem<B> {
    pub(crate) linear: LinearSystem<B>,
    elements: Vec<NewtonElement>,
    pub(crate) accepted_states: Vec<Vec<Real>>,
    accepted_factor: Option<Real>,
    pub(crate) plan: TangentPlan,
}

pub(crate) struct Evaluation {
    /// Tangent of each element.
    pub tangents: Vec<DMat>,
    pub internal: Vec<Real>,
    /// Derivative of `internal` along the loads of `rate`, or the damping of
    /// [`Element::respond_moving`].
    pub rate: Vec<Real>,
    pub states: Vec<Vec<Real>>,
    /// Of each element.
    pub acts: Vec<Act>,
}

/// Displacements of a variable element and its forces on them, in global axes.
pub(crate) struct Act {
    pub u: Vec<Real>,
    pub force: Vec<Real>,
    /// What [`Element::respond_moving`] adds to the damping, if it adds something.
    pub damping: Vec<Real>,
}

impl<B: LinAlgBackend> NewtonSystem<B> {
    /// Joins contributions without duplicating their forces/tangents in the linear system.
    /// Nodal and equivalent loads are declared in LinearSystem. Validates
    /// nodes/DOFs/coordinates, initial history, and response at accepted u.
    /// Propagates element and assembly diagnostics without acceptance.
    pub fn new(linear: LinearSystem<B>, elements: Vec<NewtonElement>) -> EResult<Self> {
        let mut states = Vec::new();
        for e in &elements {
            let mut zero = vec![0.0; linear.dof_map().len()];
            assemble_vector(&mut zero, &e.location, &vec![0.0; e.location.len()])?;
            let width = e.element.dofs_per_node().len();
            for (node_position, indices) in e.location.chunks_exact(width).enumerate() {
                let (node, _) = linear.dof_map().label(indices[0])?;
                if linear.dof_map().coordinates(node)? != e.coords[node_position] {
                    return Err(invalid("Newton element: coordinates differ from the map."));
                }
                for (&index, &dof) in indices.iter().zip(e.element.dofs_per_node()) {
                    if linear.dof_map().label(index)? != (node, dof) {
                        return Err(invalid("Newton element: invalid node/DOF order."));
                    }
                }
            }
            let state = e.element.initial_state();
            if state.len() != e.element.state_len() {
                return Err(invalid("Invalid initial element history."));
            }
            finite(&state)?;
            states.push(state);
        }
        let locations: Vec<_> = elements.iter().map(|e| e.location.as_slice()).collect();
        let plan = TangentPlan::new(&linear, &locations)?;
        let mut result = Self {
            plan,
            linear,
            elements,
            accepted_states: states,
            accepted_factor: None,
        };
        let u = result.linear.accepted_displacement().to_vec();
        result.evaluate(&u, &[], &[], &mut || Ok(()))?;
        Ok(result)
    }

    /// Linear system and its accepted/trial displacements, read-only.
    pub fn linear_system(&self) -> &LinearSystem<B> {
        &self.linear
    }

    /// Histories from the last accepted step, in variable-element order.
    pub fn accepted_element_states(&self) -> &[Vec<Real>] {
        &self.accepted_states
    }

    /// Last absolute factor accepted by Newton; None before the first step.
    pub fn accepted_factor(&self) -> Option<Real> {
        self.accepted_factor
    }

    /// Response at some displacements, with its derivative along the loads of `rate`.
    pub(crate) fn evaluate(
        &mut self,
        free: &[Real],
        cases: &[(CaseRef, Real)],
        rate: &[(CaseRef, Real)],
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Evaluation> {
        let respond = |e: &NewtonElement, u: &[Real], state: &[Real]| {
            let (response, change) = e.respond(u, state, cases, rate)?;
            Ok((response, if rate.is_empty() { vec![] } else { change }))
        };
        self.gather(free, respond, check)
    }

    /// Response in a step of a motion, with the damping of the elements that depends on their
    /// history. `moving` has the velocities over the free displacements.
    pub(crate) fn evaluate_moving(
        &mut self,
        free: &[Real],
        cases: &[(CaseRef, Real)],
        moving: &Moving<'_>,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Evaluation> {
        let constraints = self.linear.constraints();
        let mut velocity = constraints.expand(moving.velocity)?;
        // What a support imposes does not move.
        let still = constraints.expand(&vec![0.0; free.len()])?;
        velocity.iter_mut().zip(still).for_each(|(v, s)| *v -= s);
        let respond = |e: &NewtonElement, u: &[Real], state: &[Real]| {
            let own: Vec<_> = e.location.iter().map(|i| velocity[i.0 as usize]).collect();
            let moving = Moving {
                velocity: &own,
                ..*moving
            };
            let loads = e.acting(cases)?;
            e.checked(
                e.element
                    .respond_moving(&e.ctx(), u, state, &loads, &moving)?,
            )
        };
        self.gather(free, respond, check)
    }

    fn gather(
        &self,
        free: &[Real],
        respond: impl Fn(&NewtonElement, &[Real], &[Real]) -> EResult<(ElementResponse, Vec<Real>)>,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Evaluation> {
        check()?;
        let global = self.linear.constraints().expand(free)?;
        let mut internal = self.linear.global_internal_force(free)?;
        let mut change = vec![0.0; internal.len()];
        let mut tangents = Vec::with_capacity(self.elements.len());
        let mut states = Vec::with_capacity(self.elements.len());
        let mut acts = Vec::with_capacity(self.elements.len());
        for (e, state) in self.elements.iter().zip(&self.accepted_states) {
            check()?;
            let u: Vec<_> = e.location.iter().map(|i| global[i.0 as usize]).collect();
            let (response, besides) = respond(e, &u, state)?;
            // Validated in `new`.
            accumulate(&mut internal, &e.location, &response.internal_force)?;
            if !besides.is_empty() {
                accumulate(&mut change, &e.location, &besides)?;
            }
            tangents.push(response.tangent);
            states.push(response.trial_state);
            acts.push(Act {
                u,
                force: response.internal_force,
                damping: besides,
            });
        }
        Ok(Evaluation {
            tangents,
            internal,
            rate: change,
            states,
            acts,
        })
    }

    /// Stiffness of each variable element, with its place, in equilibrium with some cases, which
    /// it applies from the accepted state. The error is that of the iteration if they cannot be
    /// balanced.
    pub fn tangents_under(
        &mut self,
        cases: &[(CaseRef, Real)],
        tolerance: Real,
        max_iterations: u32,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Vec<(Vec<DofIndex>, DMat)>> {
        crate::pushover::hold(self, cases, tolerance, max_iterations, check)?;
        let u = self.linear.accepted_displacement().to_vec();
        let found = self.evaluate(&u, cases, &[], check)?;
        let places = self.elements.iter().map(|e| e.location.clone());
        Ok(places.zip(found.tangents).collect())
    }

    /// Global indices of the displacements of each element.
    pub(crate) fn locations(&self) -> impl Iterator<Item = &[DofIndex]> {
        self.elements.iter().map(|e| e.location.as_slice())
    }

    /// Response of one element from its accepted history.
    pub(crate) fn respond(
        &self,
        index: usize,
        u: &[Real],
        cases: &[(CaseRef, Real)],
    ) -> EResult<ElementResponse> {
        let state = &self.accepted_states[index];
        Ok(self.elements[index].respond(u, state, cases, &[])?.0)
    }

    /// [`Element::hinge_work`] of each element from the accepted history to another one.
    pub(crate) fn hinge_work(&self, trial: &[Vec<Real>]) -> EResult<Vec<[Real; 2]>> {
        let elements = self.elements.iter().zip(&self.accepted_states).zip(trial);
        elements
            .map(|((e, from), to)| e.element.hinge_work(from, to))
            .collect()
    }

    /// Whether the tangent of some element is not the whole derivative of its force.
    pub(crate) fn symmetrized(&self) -> bool {
        self.elements.iter().any(|e| e.element.symmetrized())
    }

    /// Whether some element softens.
    pub(crate) fn softens(&self) -> bool {
        self.elements.iter().any(|e| e.element.softens())
    }

    /// Changes the tangents of the elements that soften for their steady stiffness at `free`,
    /// where they gave the histories `trial`.
    pub(crate) fn steady_tangents(
        &self,
        free: &[Real],
        cases: &[(CaseRef, Real)],
        trial: &[Vec<Real>],
        tangents: &mut [DMat],
    ) -> EResult<()> {
        let global = self.linear.constraints().expand(free)?;
        let parts = self.elements.iter().zip(&self.accepted_states);
        for (((e, state), trial), tangent) in parts.zip(trial).zip(tangents) {
            if !e.element.softens() {
                continue;
            }
            let u: Vec<_> = e.location.iter().map(|i| global[i.0 as usize]).collect();
            let loads = e.acting(cases)?;
            let steady = e
                .element
                .steady_tangent(&e.ctx(), &u, state, trial, &loads)?;
            if let Some(steady) = steady {
                *tangent = steady;
            }
        }
        Ok(())
    }

    /// Reduced tangent of an evaluation.
    pub(crate) fn tangent(&self, evaluation: &Evaluation) -> EResult<SymMatrix> {
        self.plan.assemble(1.0, None, evaluation.tangents.iter())
    }
}

/// Independent criteria; None disables a criterion, and meeting only one active
/// criterion is never enough. Tolerances are relative, finite, and strictly positive.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NewtonOptions {
    /// Maximum number of corrections/factorizations per step; must be > 0.
    pub max_iterations: u32,
    /// Tolerance for ‖R_f‖∞ / force_scale.
    pub force_tolerance: Option<Real>,
    /// Tolerance for ‖Δu_f‖∞ / displacement_scale.
    pub displacement_tolerance: Option<Real>,
    /// Tolerance for |Δu_fᵀR_f| / energy_scale.
    pub energy_tolerance: Option<Real>,
    /// Positive SI force/moment scale, chosen by the caller.
    pub force_scale: Real,
    /// Positive SI translation/rotation scale, chosen by the caller.
    pub displacement_scale: Real,
    /// Positive SI work scale, chosen by the caller.
    pub energy_scale: Real,
    /// Shortens a correction whose unbalanced forces oppose it more than the initial ones
    /// drove it. For elements that crack or crush, whose stiffness drops at once.
    pub shorten: bool,
}

impl Default for NewtonOptions {
    fn default() -> Self {
        Self {
            max_iterations: 25,
            force_tolerance: Some(1e-10),
            displacement_tolerance: None,
            energy_tolerance: None,
            force_scale: 1.0,
            displacement_scale: 1.0,
            energy_scale: 1.0,
            shorten: false,
        }
    }
}

impl NewtonOptions {
    fn validate(&self) -> EResult<()> {
        let tolerances = [
            self.force_tolerance,
            self.displacement_tolerance,
            self.energy_tolerance,
        ];
        let scales = [self.force_scale, self.displacement_scale, self.energy_scale];
        finite(&scales)?;
        for tolerance in tolerances.into_iter().flatten() {
            finite(&[tolerance])?;
        }
        if self.max_iterations == 0
            || tolerances.iter().all(Option::is_none)
            || scales.iter().any(|s| *s <= 0.0)
            || tolerances.into_iter().flatten().any(|t| t <= 0.0)
        {
            return Err(invalid("Newton: invalid maximum, criteria, or scales."));
        }
        Ok(())
    }
}

/// Report of an attempted step; norms at the end of its last correction.
#[derive(Clone, Debug, PartialEq)]
pub struct NewtonStepReport {
    /// Requested absolute factor; not an increment relative to the previous step.
    pub load_factor: Real,
    /// Corrections performed; one factorization and solve per correction.
    pub iterations: u32,
    /// ‖R_f‖∞ in SI after updating u.
    pub force_norm: Real,
    /// ‖Δu_f‖∞ of the last correction in SI.
    pub displacement_norm: Real,
    /// |Δu_fᵀR_f| in SI with the updated residual.
    pub energy_norm: Real,
    /// Force norm divided by its scale.
    pub relative_force_norm: Real,
    /// Displacement norm divided by its scale.
    pub relative_displacement_norm: Real,
    /// Energy norm divided by its scale.
    pub relative_energy_norm: Real,
    /// All active tolerances satisfied.
    pub converged: bool,
}

/// Terminal result; vectors and histories are always the ACCEPTED ones.
#[derive(Clone, Debug, PartialEq)]
pub struct NewtonResults {
    /// Completed or NotConverged; infrastructure errors use EResult.
    pub status: Status,
    /// Requested case.
    pub case: CaseRef,
    /// Options and scales actually used.
    pub options: NewtonOptions,
    /// Attempts in order, including the failed step; no subsequent step is attempted.
    pub steps: Vec<NewtonStepReport>,
    /// Last accepted factor, or None if no step was accepted.
    pub accepted_factor: Option<Real>,
    /// Free displacements of the last accepted step, m/rad.
    pub free_displacements: Vec<Real>,
    /// Accepted global displacements with constant prescribed values, m/rad.
    pub global_displacements: Vec<Real>,
    /// Accepted histories, independent copy in element order.
    pub element_states: Vec<Vec<Real>>,
}

/// Static full Newton with load control and explicit commit per step.
pub struct StaticNewton;

impl StaticNewton {
    /// Method identifier.
    pub const KIND: &'static str = "static.newton";

    /// Runs exactly the list of factors λ_k on one case, with its loads and the displacements
    /// that [`LinearSystem::set_settlements`] gives it. These are absolute
    /// factors: [0.25, 0.5, 1] ends at F_total, not 1.75 F_total. Unloading,
    /// zero/negative factors, and explicit repetitions are allowed.
    /// Validates the entire list before acceptance. ENG-E-0010 for empty list/options,
    /// ENG-E-0008 for nonfinite values, ENG-E-0006 for singular tangent with node/DOF.
    /// On nonconvergence or error, discards trials and retains u/history of the
    /// last accepted step, without retries. Does not implement the analysis/1 facade.
    pub fn run<B: LinAlgBackend>(
        system: &mut NewtonSystem<B>,
        case: &CaseRef,
        factors: &[Real],
        options: NewtonOptions,
    ) -> EResult<NewtonResults> {
        Self::run_with(system, case, factors, options, || Ok(()))
    }

    /// Cooperative variant: checks before each step, evaluation, and iteration
    /// and before accepting state. On error, retains the last accepted step
    /// and reverts trial state, like [`Self::run`].
    pub fn run_with<B: LinAlgBackend>(
        system: &mut NewtonSystem<B>,
        case: &CaseRef,
        factors: &[Real],
        options: NewtonOptions,
        mut check: impl FnMut() -> EResult<()>,
    ) -> EResult<NewtonResults> {
        let result = Self::run_inner(system, case, factors, options, &mut check);
        system.linear.rollback();
        result
    }

    fn run_inner<B: LinAlgBackend>(
        system: &mut NewtonSystem<B>,
        case: &CaseRef,
        factors: &[Real],
        options: NewtonOptions,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<NewtonResults> {
        options.validate()?;
        if factors.is_empty() {
            return Err(invalid("Newton: empty factor list."));
        }
        finite(factors)?;
        // Also validates λF products before the first commit.
        for &factor in factors {
            check()?;
            system.linear.global_force(case, factor)?;
        }
        let mut steps = Vec::new();
        let mut status = Status::Completed;
        for &factor in factors {
            check()?;
            system.linear.settle(&[(case.clone(), factor)])?;
            let force = system.linear.global_force(case, factor)?;
            let mut u = system.linear.accepted_displacement().to_vec();
            let cases = [(case.clone(), factor)];
            let mut evaluation = system.evaluate(&u, &cases, &[], check)?;
            let mut residual = free_residual(system, &force, &evaluation.internal)?;
            let mut secants = system.symmetrized().then(Secants::default);
            let mut softening = Softening::of(system, false);
            for iteration in 1..=options.max_iterations {
                check()?;
                if softening.as_ref().is_some_and(Softening::steady) {
                    let tangents = &mut evaluation.tangents;
                    system.steady_tangents(&u, &cases, &evaluation.states, tangents)?;
                }
                let tangent = system.tangent(&evaluation)?;
                let mut delta = system
                    .linear
                    .solve_correction_with_check(&tangent, &residual, check)?;
                if let Some(secants) = &mut secants {
                    delta = secants.improve(&delta, &residual);
                }
                let first = work(&delta, &residual)?.abs();
                let (from, full, mut part) = (u.clone(), delta.clone(), 1.0);
                for cut in 0..=MAX_CUTS {
                    for ((value, from), correction) in u.iter_mut().zip(&from).zip(&delta) {
                        *value = from + correction;
                    }
                    finite(&u)?;
                    evaluation = system.evaluate(&u, &cases, &[], check)?;
                    residual = free_residual(system, &force, &evaluation.internal)?;
                    if !(options.shorten || softening.is_some()) || cut == MAX_CUTS {
                        break;
                    }
                    let after = work(&full, &residual)?;
                    if after >= -first {
                        break;
                    }
                    // Zero of the line between the start and here, with a floor.
                    part *= (first / (first - after)).max(0.1);
                    delta = full.iter().map(|d| part * d).collect();
                }
                if let Some(secants) = &mut secants {
                    secants.moved(delta.clone());
                }
                let report = report(factor, iteration, &residual, &delta, options)?;
                if let Some(softening) = &mut softening {
                    softening.learn(report.relative_force_norm);
                }
                if report.converged {
                    check()?;
                    // The entire response and history were validated at exactly u.
                    // Linear accept is fallible/atomic; only buffers are moved afterward.
                    system.linear.accept(&u)?;
                    system.accepted_states = evaluation.states;
                    system.accepted_factor = Some(factor);
                    steps.push(report);
                    break;
                }
                if iteration == options.max_iterations {
                    steps.push(report);
                    status = Status::NotConverged;
                    break;
                }
            }
            if status == Status::NotConverged {
                break;
            }
        }
        // What was accepted, and not the factor that did not converge.
        let settled = system.accepted_factor.map(|factor| (case.clone(), factor));
        system.linear.settle(settled.as_slice())?;
        let free_displacements = system.linear.accepted_displacement().to_vec();
        Ok(NewtonResults {
            status,
            case: case.clone(),
            options,
            steps,
            accepted_factor: system.accepted_factor,
            global_displacements: system.linear.constraints().expand(&free_displacements)?,
            free_displacements,
            element_states: system.accepted_states.clone(),
        })
    }
}

pub(crate) fn free_residual<B: LinAlgBackend>(
    system: &NewtonSystem<B>,
    force: &[Real],
    internal: &[Real],
) -> EResult<Vec<Real>> {
    let left: Vec<_> = force.iter().zip(internal).map(|(f, i)| f - i).collect();
    // The dependent displacements of a diaphragm bring their forces to its master.
    let result = system.linear.constraints().project_force(&left)?;
    finite(&result)?;
    Ok(result)
}

fn work(delta: &[Real], residual: &[Real]) -> EResult<Real> {
    let mut work = 0.0;
    for (&d, &r) in delta.iter().zip(residual) {
        let term = d * r;
        finite(&[term])?;
        work += term;
        finite(&[work])?;
    }
    Ok(work)
}

fn report(
    factor: Real,
    iterations: u32,
    residual: &[Real],
    delta: &[Real],
    options: NewtonOptions,
) -> EResult<NewtonStepReport> {
    let norm = |v: &[Real]| v.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
    let force_norm = norm(residual);
    let displacement_norm = norm(delta);
    let energy_norm = work(delta, residual)?.abs();
    let relative_force_norm = force_norm / options.force_scale;
    let relative_displacement_norm = displacement_norm / options.displacement_scale;
    let relative_energy_norm = energy_norm / options.energy_scale;
    finite(&[
        relative_force_norm,
        relative_displacement_norm,
        relative_energy_norm,
    ])?;
    let satisfied = |t: Option<Real>, value: Real| t.is_none_or(|tol| value <= tol);
    let converged = satisfied(options.force_tolerance, relative_force_norm)
        && satisfied(options.displacement_tolerance, relative_displacement_norm)
        && satisfied(options.energy_tolerance, relative_energy_norm);
    Ok(NewtonStepReport {
        load_factor: factor,
        iterations,
        force_norm,
        displacement_norm,
        energy_norm,
        relative_force_norm,
        relative_displacement_norm,
        relative_energy_norm,
        converged,
    })
}
