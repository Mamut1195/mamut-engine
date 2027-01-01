//! V1 boundaries; all errors reuse EngineError from the core.
use crate::*;
use std::sync::Arc;

/// Pure, thread-safe uniaxial law, uniaxial/1 contract.
///
/// # Inputs and units
/// Dimensionless total strain for material, or relative displacement in m
/// for a spring; finite committed history of length state_len.
/// # Outputs and invariants
/// Stress in Pa or force in N and its consistent derivative (relative FD error < 1e-6).
/// All history is flat, finite, and owned by the caller. Repeating the committed
/// input reproduces the committed stress. Does not modify self or committed;
/// each kind declares its validity range and nondifferentiable points.
/// # Errors
/// ENG-E-0008 for nonfinite values/overflow; ENG-E-0010 for invalid history or
/// range. Other physical errors must declare a core code and context.
pub trait UniaxialLaw: Send + Sync {
    /// Stable custom name; without units or side effects.
    fn kind(&self) -> &'static str;
    /// uniaxial/1 identity; compatible minor version.
    fn contract(&self) -> ContractId {
        ContractId::new("uniaxial", 1, 0)
    }
    /// Exact length of committed and trial history.
    fn state_len(&self) -> usize;
    /// Finite initial history in the units documented by kind.
    fn initial_state(&self) -> Vec<Real>;
    /// Finite initial tangent, Pa or N/m; consistent with the initial origin.
    fn initial_tangent(&self) -> Real;
    /// Evaluates TOTAL strain and COMMITTED state; returns a trial response.
    /// Does not implicitly commit history; errors and units as specified by this trait.
    fn respond(&self, strain: Real, committed: &[Real]) -> EResult<UniaxialResponse>;
    /// [`Self::respond`] that writes the trial history, of length state_len, in `trial` and
    /// returns `[stress, tangent]`. A section with many fibers calls it once per fiber, so a
    /// law can avoid a memory request each time. By default it calls `respond`.
    fn respond_into(
        &self,
        strain: Real,
        committed: &[Real],
        trial: &mut [Real],
    ) -> EResult<[Real; 2]> {
        let response = self.respond(strain, committed)?;
        if response.trial_state.len() != trial.len() {
            return Err(EngineError::new(
                "ENG-E-0012",
                "Fiber history changed its length.",
            ));
        }
        trial.copy_from_slice(&response.trial_state);
        Ok([response.stress, response.tangent])
    }
    /// The same law for a point that stands for a length `1/ratio` times the one in which
    /// the material softens: the strain lost while softening is multiplied by `ratio`, so
    /// the shortening that crushes the material does not depend on the mesh.
    /// None if the law does not soften.
    fn over_length(&self, _ratio: Real) -> EResult<Option<Arc<dyn UniaxialLaw>>> {
        Ok(None)
    }
    /// Strain that has in the law as it was written the stress that `strain` has in a law of
    /// [`Self::over_length`] with that `ratio`.
    fn written_strain(&self, strain: Real, _ratio: Real) -> Real {
        strain
    }
}

/// Pure, thread-safe section law, section/1 contract.
///
/// # Inputs and units
/// D2 e=[ε0, κz]; D3 e=[ε0, κy, κz, θ′]; ε0 dimensionless and the rest m⁻¹.
/// Finite flat committed state of length state_len.
/// # Outputs and invariants
/// D2 s=[N, Mz]; D3 s=[N, My, Mz, T], N and N·m. Symmetric tangent v1,
/// consistent derivative of s with respect to e with relative FD error < 1e-6.
/// Does not modify self or committed; repeating committed e reproduces committed s.
/// All output is finite and trial_state has length state_len.
/// # Errors
/// ENG-E-0010 for invalid sizes or range; ENG-E-0008 for nonfinite values.
pub trait SectionLaw: Send + Sync {
    /// Custom section name and its documented physical range.
    fn kind(&self) -> &'static str;
    /// section/1 identity.
    fn contract(&self) -> ContractId;
    /// Dimension determining two or four generalized strains.
    fn dim(&self) -> Dim;
    /// Exact length of the flat state.
    fn state_len(&self) -> usize;
    /// Finite initial history; units defined by kind.
    fn initial_state(&self) -> Vec<Real>;
    /// Responds to TOTAL strains using COMMITTED history without mutating it.
    /// Returns resultants, tangent, and trial state; errors as specified by the trait.
    fn respond(&self, e: &[Real], committed: &[Real]) -> EResult<SectionResponse>;
}

/// Pure, thread-safe element, element/1 contract.
///
/// # Inputs and units
/// Context with n_nodes coordinates in m and resolved SI parameters. TOTAL
/// global u_e, node then dofs_per_node: translations in m and rotations in rad.
/// COMMITTED state of length state_len. D2 requires X-Y and Z=0.
/// # Outputs and invariants
/// Global forces in N and moments in N·m; length n_nodes × dofs_per_node.len().
/// Square symmetric tangent and mass v1; FD-consistent tangent < 1e-6.
/// Three D2 and six D3 rigid modes without internal force for initial history without
/// prestress in elements without external connection. A Winkler bed attached to the ground
/// resists transverse rigid motions by definition of its kind. Covariance of forces, tangent, and mass under rotation of
/// the global system.
/// Finite and deterministic response; repeating the committed displacement reproduces
/// committed forces. Never mutates self, context, or history.
/// # Errors
/// ENG-E-0010 for unsupported dimension, sizes, parameters, loads, or stations;
/// ENG-E-0005 for zero length; ENG-E-0008 for nonfinite values/overflow.
/// Absence of mass or geometric stiffness is indicated by None, not an error.
pub trait Element: Send + Sync {
    /// Custom kind; documents assumptions, physical range, and supported loads.
    fn kind(&self) -> &'static str;
    /// element/1 identity.
    fn contract(&self) -> ContractId;
    /// Number of nodes in the context and vectors.
    fn n_nodes(&self) -> usize;
    /// Active components per node, distinct and in vector order.
    fn dofs_per_node(&self) -> &'static [Dof];
    /// Exact history length; no history by default.
    fn state_len(&self) -> usize {
        0
    }
    /// Finite initial history; empty by default.
    fn initial_state(&self) -> Vec<Real> {
        Vec::new()
    }
    /// Coordinates between which the element deforms and stations are measured.
    /// The nodes, unless rigid arms separate them from the ends.
    fn span(&self, ctx: &ElementCtx<'_>) -> EResult<Vec<[Real; 3]>> {
        Ok(ctx.coords.to_vec())
    }
    /// Positions x/L of the interior nodes of a member, in order; empty by default.
    /// They follow both end nodes in the context and in every vector, but the end actions
    /// of [`Self::recover`] are only those of the ends.
    fn joints(&self) -> Vec<Real> {
        Vec::new()
    }
    /// Unknowns at each end, besides those of its node, that the parts of a divided member
    /// share with their neighbors, such as the rate of twist. In every vector they go after
    /// all the nodes, first those of i and then those of j. An element that has them is only a
    /// part: the divided member condenses them. None by default.
    fn shared_unknowns(&self) -> usize {
        0
    }
    /// Values of what the parts of a divided member share, from i to j and with both ends,
    /// when its nodes move `u_e` without loads on it; empty if they share nothing.
    fn shared_values(&self, _ctx: &ElementCtx<'_>, _u_e: &[Real]) -> EResult<Vec<Real>> {
        Ok(Vec::new())
    }
    /// Evaluates TOTAL u_e and COMMITTED state; returns force, tangent, and trial.
    fn respond(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
    ) -> EResult<ElementResponse>;
    /// [`Self::respond`] with span `loads` acting, for elements whose interior depends on
    /// them, and the derivative of the internal force along the loads `rate`. The internal
    /// force still balances [`Self::load_vector`]. By default the loads change nothing.
    fn respond_loaded(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        _loads: &[MemberLoad],
        _rate: &[MemberLoad],
    ) -> EResult<(ElementResponse, Vec<Real>)> {
        let response = self.respond(ctx, u_e, committed)?;
        let rate = vec![0.0; response.internal_force.len()];
        Ok((response, rate))
    }
    /// [`Self::respond_loaded`] in a step of a motion, for elements whose own damping depends on
    /// their history. The caller already has the matrix of that damping; the vector is what the
    /// force of the damping has besides that matrix by the velocities, and the tangent includes
    /// its derivative. By default the element has no such damping, and the vector is empty.
    fn respond_moving(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
        _moving: &Moving<'_>,
    ) -> EResult<(ElementResponse, Vec<Real>)> {
        let (response, _) = self.respond_loaded(ctx, u_e, committed, loads, &[])?;
        Ok((response, Vec::new()))
    }
    /// Returns mass (kg, kg·m, and kg·m² according to DOF) or None if absent;
    /// validates context and returns the errors defined above.
    fn mass(&self, ctx: &ElementCtx<'_>, kind: MassKind) -> EResult<Option<DMat>>;
    /// Load of the element's own mass under a global acceleration, m/s²: a gravity of
    /// `[0, 0, -9.80665]` weighs downward. Zero with a zero density.
    /// ENG-E-0013 for an element that has no density, so that its weight is never omitted.
    fn self_weight(&self, _acceleration: [Real; 3]) -> EResult<MemberLoad> {
        Err(EngineError::new(
            "ENG-E-0013",
            format!("{}: it has no density to weigh it.", self.kind()),
        ))
    }
    /// Returns global Kg computed with the axial force from u_e, or None if unsupported.
    /// Same units/sizes as tangent; does not commit history.
    fn geometric_stiffness(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
    ) -> EResult<Option<DMat>>;
    /// Same Kg with the axial force that also balances the span `loads`, which may
    /// vary along the element. Span loads keep their global direction.
    /// ENG-E-0013 with loads unless the element implements it.
    fn loaded_geometric_stiffness(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
    ) -> EResult<Option<DMat>> {
        if !loads.is_empty() {
            return Err(EngineError::new(
                "ENG-E-0013",
                format!("{}: Kg does not support span loads.", self.kind()),
            ));
        }
        self.geometric_stiffness(ctx, u_e, committed)
    }
    /// Terms that `loaded_geometric_stiffness(ctx, reference, committed, reference_loads)`
    /// adds to [`Self::recover`] at the displacements `u_e`: the end actions Kg u_e in
    /// local axes and the stations that balance them. None if not implemented.
    fn geometric_recover(
        &self,
        _ctx: &ElementCtx<'_>,
        _reference: (&[Real], &[MemberLoad]),
        _u_e: &[Real],
        _committed: &[Real],
        _stations: &[Real],
    ) -> EResult<Option<GeometricOutput>> {
        Ok(None)
    }
    /// Terms that the moments, shears, and torsion of the reference add to
    /// [`Self::loaded_geometric_stiffness`], which has only those of the axial force. With them
    /// a member can turn over sideways. None if it has none, as in a plane.
    fn lateral_stiffness(
        &self,
        _ctx: &ElementCtx<'_>,
        _reference: &SectionReference<'_>,
    ) -> EResult<Option<DMat>> {
        Ok(None)
    }
    /// Terms that [`Self::lateral_stiffness`] adds to the end actions and stations at the
    /// displacements `u_e`. The moments become those about the turned axes of each section.
    fn lateral_recover(
        &self,
        _ctx: &ElementCtx<'_>,
        _reference: &SectionReference<'_>,
        _u_e: &[Real],
        _stations: &[Real],
    ) -> EResult<Option<ElementOutput>> {
        Ok(None)
    }
    /// Converts a span load to global nodal forces/moments;
    /// vector length equal to respond; rejects unsupported components.
    fn load_vector(&self, ctx: &ElementCtx<'_>, load: &MemberLoad) -> EResult<Vec<Real>>;
    /// Global nodal loads equivalent to a change that the element carries by itself and
    /// [`Self::recover`] includes, but not [`Self::respond`]: the model applies them at the
    /// nodes. None without such a change.
    fn initial_loads(&self, _ctx: &ElementCtx<'_>) -> EResult<Option<Vec<Real>>> {
        Ok(None)
    }
    /// Recovers local actions at end faces and stations x/L in `[0,1]`,
    /// in the requested order, including span loads. Does not modify history.
    fn recover(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        committed: &[Real],
        loads: &[MemberLoad],
        stations: &[Real],
    ) -> EResult<ElementOutput>;
    /// Whether the force can fall while the displacements grow; then [`Self::steady_tangent`]
    /// gives a stiffness.
    fn softens(&self) -> bool {
        false
    }
    /// Stiffness without the softening of the tangent, for corrections that must lower the
    /// energy where the tangent does not lead anywhere. `trial` is the history that
    /// [`Self::respond_loaded`] gave for these displacements and `loads`. `None` for elements
    /// that never soften.
    fn steady_tangent(
        &self,
        _ctx: &ElementCtx<'_>,
        _u_e: &[Real],
        _committed: &[Real],
        _trial: &[Real],
        _loads: &[MemberLoad],
    ) -> EResult<Option<DMat>> {
        Ok(None)
    }
    /// Whether the tangent is the symmetric part of the derivative of the force, or leaves out
    /// some of it, so that Newton alone converges by a constant factor. Not where that part only
    /// counts now and then, as in concrete that cracks in two directions at once.
    fn symmetrized(&self) -> bool {
        false
    }
    /// State of the plastic hinges of the element; empty if it has none.
    fn hinge_states(
        &self,
        _ctx: &ElementCtx<'_>,
        _u_e: &[Real],
        _committed: &[Real],
        _loads: &[MemberLoad],
    ) -> EResult<Vec<HingeState>> {
        Ok(Vec::new())
    }
    /// Work of the plastic hinges between two accepted histories, N·m: the mean of the moments
    /// of both by the change of the plastic rotations. All of it, and the part of the moments of
    /// [`Self::respond_moving`]'s damping. Zero without hinges.
    fn hinge_work(&self, _from: &[Real], _to: &[Real]) -> EResult<[Real; 2]> {
        Ok([0.0; 2])
    }
    /// Displacement and force of a seismic isolator; `None` for the other elements.
    fn isolator_state(
        &self,
        _ctx: &ElementCtx<'_>,
        _u_e: &[Real],
        _committed: &[Real],
    ) -> EResult<Option<IsolatorState>> {
        Ok(None)
    }
    /// State of the sections the element integrates; empty if it has none to show.
    fn section_states(
        &self,
        _ctx: &ElementCtx<'_>,
        _u_e: &[Real],
        _committed: &[Real],
        _loads: &[MemberLoad],
    ) -> EResult<Vec<SectionState>> {
        Ok(Vec::new())
    }
}

/// Element with a surface instead of a span: its results are resultants per width at
/// points, and [`Element::recover`] does not apply.
pub trait SurfaceElement: Element {
    /// Global directions of local x, y, and the normal z.
    fn axes(&self, ctx: &ElementCtx<'_>) -> EResult<[[Real; 3]; 3]>;

    /// Resultants for TOTAL global displacements `u_e`: the center first, then the
    /// corners in node order.
    fn recover_surface(&self, ctx: &ElementCtx<'_>, u_e: &[Real]) -> EResult<Vec<SurfacePoint>>;

    /// [`Self::recover_surface`] with the loads of the element: a [`MemberLoad::SurfaceStrain`]
    /// causes no resultants by itself. ENG-E-0013 if the element does not take one.
    fn recover_loaded_surface(
        &self,
        ctx: &ElementCtx<'_>,
        u_e: &[Real],
        loads: &[MemberLoad],
    ) -> EResult<Vec<SurfacePoint>> {
        let strain = |load: &MemberLoad| matches!(load, MemberLoad::SurfaceStrain { .. });
        if loads.iter().any(strain) {
            return Err(EngineError::new(
                "ENG-E-0013",
                "This element does not take strains without stress.",
            ));
        }
        self.recover_surface(ctx, u_e)
    }
}

/// Thread-safe element factory, without assembly or backend access.
///
/// # Inputs, outputs, and units
/// Minimal in-memory JSON, with SI properties according to the schema and a borrowed
/// ModelView with unique references and coordinates in m. Returns an element independent
/// of the view's lifetime; does not modify the model.
/// # Invariants and errors
/// Validates required fields, types, range, references, and dimension against the
/// declared schema. Element kind equal to the factory kind, element/1.
/// ENG-E-0010 for schema/dimension, ENG-E-0003 for missing references,
/// ENG-E-0008 for nonfinite values. Does not parse JSON or use serde.
pub trait ElementFactory: Send + Sync {
    /// Custom name equal to that of the constructed element.
    fn kind(&self) -> &'static str;
    /// JSON Schema as valid JSON text; without implicit units.
    fn params_schema(&self) -> String;
    /// Validates SI parameters and borrowed model, and constructs an owned element.
    fn build(&self, params: &JsonValue, model: &ModelView<'_>) -> EResult<Box<dyn Element>>;
}

/// Internal boundary between analysis method and assembled system.
///
/// # Inputs, outputs, and units
/// Reduced vectors of n_free_dofs, displacements in m/rotations in rad, forces in N/
/// moments in N·m. Square matrices of the same order; masses in kg/inertias in kg·m².
/// External forces by CaseRef and dimensionless factor. The producer declares
/// the scaling needed for relative norms with mixed components.
/// # Invariants
/// Each operation completely overwrites out, never accumulates. Symmetric tangent and
/// mass. Evaluations use the last committed state and do not commit it
/// implicitly. accept(u) will reevaluate/commit exactly u, atomically;
/// rollback discards every trial and preserves the last committed state, without failing.
/// # Errors
/// ENG-E-0010 for sizes/context; ENG-E-0008 for nonfinite values;
/// ENG-E-0003 for a missing case; ENG-E-0012 for inconsistent internal state.
/// An index for dof_label must be valid; out of range may cause a panic.
pub trait SystemView {
    /// Number of free equations in reduced order.
    fn n_free_dofs(&self) -> usize;
    /// Symmetric pattern of that order; without numerical analysis.
    fn pattern(&self) -> &SparsityPattern;
    /// Overwrites out with dF_int/du at TOTAL u, without committing state.
    fn tangent(&mut self, u: &[Real], out: &mut SymMatrix) -> EResult<()>;
    /// Overwrites out with reduced global internal forces for TOTAL u.
    fn internal_force(&mut self, u: &[Real], out: &mut [Real]) -> EResult<()>;
    /// Overwrites out with mass of the requested type; zero if there is no mass.
    fn mass(&mut self, kind: MassKind, out: &mut SymMatrix) -> EResult<()>;
    /// Overwrites out with geometric stiffness using the axial force from u.
    fn geometric(&mut self, u: &[Real], out: &mut SymMatrix) -> EResult<()>;
    /// Overwrites case forces scaled by factor; does not modify the system.
    fn external_force(&self, case: &CaseRef, factor: Real, out: &mut [Real]) -> EResult<()>;
    /// Commits exactly u and its reevaluated history; preserves committed state on failure.
    fn accept(&mut self, u: &[Real]) -> EResult<()>;
    /// Discards trial and restores committed history; infallible and idempotent.
    fn rollback(&mut self);
    /// Node/DOF label for a valid reduced global index; precondition d < n.
    fn dof_label(&self, d: DofIndex) -> (NodeId, Dof);
}

/// Thread-safe method, analysis/1 contract, without direct access to nodes/elements.
///
/// # Inputs and units
/// Reduced system, minimal JSON settings with SI units and explicit strategies,
/// SI result sink and cooperative control. requires declares capabilities.
/// # Outputs and invariants
/// Always reports relative norms and tolerances used. NotConverged preserves the
/// last committed state, without hidden retries. Unstable indicates loss of
/// stability; Cancelled preserves the last committed state. Completed requires convergence.
/// Mechanisms are diagnosed as ENG-E-0006 with node/DOF. Does not publish trials as
/// committed states. Full results/1 provenance is added in the facade.
/// # Errors
/// ENG-E-0010 for invalid settings/capabilities; ENG-E-0008 for nonfinite values;
/// propagates system and sink errors. Discards trials on error or cancellation.
/// Nonconvergence is returned as an outcome, not an infrastructure error.
pub trait AnalysisMethod: Send + Sync {
    /// Stable custom method identifier.
    fn id(&self) -> &'static str;
    /// Semantic major, minor, and patch version.
    fn version(&self) -> (u16, u16, u16);
    /// analysis/1 identity.
    fn contract(&self) -> ContractId;
    /// Textual JSON Schema for settings and explicit strategies.
    fn settings_schema(&self) -> String;
    /// Capabilities required before execution.
    fn requires(&self) -> Requirements;
    /// Executes and emits committed results, norms, tolerances, and diagnostics.
    /// Errors as specified by this trait; respects cancelled before committing each step.
    fn run(
        &self,
        sys: &mut dyn SystemView,
        settings: &JsonValue,
        sink: &mut dyn ResultSink,
        ctl: &dyn RunControl,
    ) -> EResult<AnalysisOutcome>;
}

/// Cooperative control without modifying the system.
///
/// Input: finite dimensionless progress in `[0,1]` and note in Spanish.
/// Output: cancellation observation; no infrastructure errors or panic
/// for valid inputs. Progress must be monotonic within a run.
/// The method queries cancelled between steps and before committing; the observation
/// may change through external intervention. Does not require a threading model.
pub trait RunControl {
    /// Publishes finite fraction `[0,1]` and note; does not alter computation state.
    fn progress(&self, fraction: Real, note: &str);
    /// Returns true if stopping was requested; neither commits nor rolls back the system.
    fn cancelled(&self) -> bool;
}

/// Sink for results/1 values, without executing computations.
///
/// Input: key with nonempty custom block/field and finite SI value; output:
/// write confirmation or error. Each put is atomic; the policy for repeated keys
/// is documented per implementation. Preserves vector order and signs.
/// ENG-E-0010 for invalid key/value, ENG-E-0008 for nonfinite values; I/O failures
/// are expressed through EngineError with context. Does not commit system history.
pub trait ResultSink {
    /// Writes an SI value at its key; propagates errors and leaves no partial write.
    fn put(&mut self, key: ResultKey, value: ResultValue) -> EResult<()>;
}
