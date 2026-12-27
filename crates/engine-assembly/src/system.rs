//! Owned linear system; global assembly, reduction, and atomic state.
use crate::{
    assemble::{
        assemble_matrix, assemble_model, location, missing_case, multiply, triplets, GlobalAssembly,
    },
    error, finite, reactions, size, Constraints, DiaphragmForces, DiaphragmNodalForce, DofMap,
    ElementContribution, PrescribedDof, Reaction, RigidDiaphragm, RigidLink, TieForces,
};
use engine_contracts::{CaseRef, MassKind, SystemView};
use engine_core::{Dof, DofIndex, EResult, EngineError, EntityRef, NodeId, Real};
use engine_linalg::{
    DMat, FactorPlan, LinAlgBackend, ModeCount, SparseMatrix, SparsityPattern, SymFactorization,
    SymMatrix, Triplet,
};
use engine_model::Model;
use std::collections::{BTreeMap, BTreeSet};

/// Deterministic global element Kg evaluator from global u_e (m/rad).
/// Does not require Send/Sync; errors propagate without modifying output or trial.
pub type GeometricEval = dyn Fn(&[Real]) -> EResult<DMat>;

/// State-dependent geometric stiffness producer, for buckling/P-Delta.
///
/// u_e contains total global displacements, including prescribed ones, in
/// location order. The producer computes axial force N from u_e and returns
/// square, finite, exactly symmetric global Kg in that same order.
/// Units: N/m, N, or N·m according to row and column translations/rotations.
/// The closure must be deterministic and not modify element history.
pub struct GeometricProducer {
    /// Distinct global indices, in element order (not reduced indices).
    pub location: Vec<DofIndex>,
    /// Global element evaluation, without Send/Sync requirements.
    pub eval: Box<GeometricEval>,
}

type GeometricBlock = (Vec<DofIndex>, Option<DMat>);

fn produced_geometric<B: LinAlgBackend>(
    backend: &mut B,
    order: usize,
    elements: &[GeometricBlock],
    producers: &[GeometricProducer],
    global: &[Real],
) -> EResult<SparseMatrix> {
    let matrices = producers
        .iter()
        .map(|p| {
            let u_e: Vec<_> = p.location.iter().map(|d| global[d.0 as usize]).collect();
            (p.eval)(&u_e)
        })
        .collect::<EResult<Vec<_>>>()?;
    let mut blocks = Vec::new();
    for (indices, matrix) in elements {
        if let Some(i) = producers.iter().position(|p| p.location == *indices) {
            blocks.push((indices.as_slice(), &matrices[i]));
        } else if let Some(matrix) = matrix {
            blocks.push((indices.as_slice(), matrix));
        }
    }
    for (p, matrix) in producers.iter().zip(&matrices) {
        if !elements.iter().any(|(indices, _)| *indices == p.location) {
            blocks.push((p.location.as_slice(), matrix));
        }
    }
    assemble_matrix(backend, order, &blocks)
}

/// System with constant K/M, optionally produced Kg, and constant supports.
///
/// Only evaluates registered Kg producers; does not convert units. Its
/// SystemView operations use total reduced vectors in m/rad, completely write out, and never
/// commit implicitly. A failure preserves outputs and states. The load
/// factor scales only F, not u_p. The initial committed state has u_f=0 and prescribed
/// u_p; this does not imply equilibrium. For scaling mixed norms, the analysis
/// method must choose explicit SI length/force scales.
pub struct LinearSystem<B> {
    backend: B,
    map: DofMap,
    constraints: Constraints,
    k: SparseMatrix,
    /// Minimum positive element K diagonal per global DOF; zero if absent.
    min_positive_element_diagonal: Vec<Real>,
    lumped: SparseMatrix,
    consistent: SparseMatrix,
    kg: SparseMatrix,
    k_free: SymMatrix,
    lumped_free: SymMatrix,
    consistent_free: SymMatrix,
    kg_free: SymMatrix,
    pattern: SparsityPattern,
    forces: BTreeMap<String, Vec<Real>>,
    nodal_forces: BTreeMap<String, Vec<Real>>,
    /// What each case moves by itself: global DOF and value.
    settlements: BTreeMap<String, Vec<(usize, Real)>>,
    /// Prescribed values without the settlements of any case.
    still: Vec<Option<Real>>,
    accepted: Vec<Real>,
    trial: Vec<Real>,
    kg_reference: Vec<Real>,
    /// Is static Kg left without a producer? Independent of whether Kg(ref) is 0.
    has_geometric: bool,
    geometric_elements: Vec<GeometricBlock>,
    geometric_producers: Vec<GeometricProducer>,
    /// Loads of the state of Kg, for the forces of the rigid links.
    link_load: Option<Vec<Real>>,
    /// Part of the last Kg that the arms of the links give.
    link_geometric: Option<SparseMatrix>,
    /// Order of the last tangent factorized, for the next one with the same pattern.
    plan: FactorPlan,
}

fn reduced<B: LinAlgBackend>(
    backend: &mut B,
    matrix: &SparseMatrix,
    constraints: &Constraints,
) -> EResult<SymMatrix> {
    let mut entries = Vec::new();
    for t in triplets(matrix) {
        for &(r, a) in constraints.free_transformation_row(DofIndex(t.row as u32))? {
            for &(c, b) in constraints.free_transformation_row(DofIndex(t.col as u32))? {
                // Accumulating a single half and mirroring the result prevents the
                // summation order from producing rounding asymmetry in Tᵀ K T.
                if r >= c {
                    let value = a * t.value * b;
                    finite(&[value])?;
                    entries.push(Triplet {
                        row: r.0 as usize,
                        col: c.0 as usize,
                        value,
                    });
                }
            }
        }
    }
    let n = constraints.free_dofs().len();
    SymMatrix::from_lower(backend.assemble(n, n, &entries)?)
}

impl<B: LinAlgBackend> LinearSystem<B> {
    /// Assembles model nodes, supports, cases, and masses plus element contributions.
    ///
    /// location indices are obtained with DofMap::new(&model.nodes).
    /// Elements are summed in input order, then nodal actions/masses
    /// in model order. Nodal masses are added to both MassKind variants.
    /// Empty cases exist and produce zero; an element load must reference
    /// a declared case. The entire boundary used here is validated; members,
    /// sections, laws, and combinations require engine-model::validate in the
    /// preceding layer and are not interpreted in this interface.
    /// Propagates ENG-E-0002/0003/0008/0010/0011; ENG-E-0012 if the backend provides
    /// a pattern inconsistent with the reduced matrices.
    pub fn from_model(
        backend: B,
        model: &Model,
        elements: &[ElementContribution],
        prescribed: &[PrescribedDof],
    ) -> EResult<Self> {
        Self::from_model_with_diaphragms(backend, model, elements, prescribed, &[])
    }

    /// Assembles and reduces through D3 XY diaphragms, without modifying Model.
    ///
    /// Preserves from_model when the list is empty. Uses u = T_f q_f + u_0,
    /// K_red = T_fᵀ K T_f and F_red = T_fᵀ F; the RHS subtracts T_fᵀ K u_0.
    /// M and Kg, including producers, receive the same transformation.
    /// Propagates diagnostics from from_model and Constraints::with_diaphragms.
    pub fn from_model_with_diaphragms(
        backend: B,
        model: &Model,
        elements: &[ElementContribution],
        prescribed: &[PrescribedDof],
        diaphragms: &[RigidDiaphragm],
    ) -> EResult<Self> {
        Self::from_model_with_links(backend, model, elements, prescribed, diaphragms, &[])
    }

    /// [`Self::from_model_with_diaphragms`] with [`RigidLink`]s beside them.
    /// Propagates diagnostics from [`Constraints::with_links`].
    pub fn from_model_with_links(
        mut backend: B,
        model: &Model,
        elements: &[ElementContribution],
        prescribed: &[PrescribedDof],
        diaphragms: &[RigidDiaphragm],
        links: &[RigidLink],
    ) -> EResult<Self> {
        let map = DofMap::new(&model.nodes)?;
        let constraints =
            Constraints::with_links(&map, &model.supports, prescribed, diaphragms, links)?;
        let GlobalAssembly {
            k,
            min_positive_element_diagonal,
            lumped,
            consistent,
            kg,
            forces,
            nodal_forces,
        } = assemble_model(&mut backend, &map, model, elements)?;
        let k_free = reduced(&mut backend, &k, &constraints)?;
        let lumped_free = reduced(&mut backend, &lumped, &constraints)?;
        let consistent_free = reduced(&mut backend, &consistent, &constraints)?;
        let kg_free = reduced(&mut backend, &kg, &constraints)?;
        // Structural union of K, M, and Kg, including their explicit zeros.
        let nf = constraints.free_dofs().len();
        let pattern =
            SparsityPattern::union(nf, &[&k_free, &lumped_free, &consistent_free, &kg_free])?;
        // Also validates the initial state's internal force with imposed u_p.
        multiply(&k, &constraints.expand(&vec![0.0; nf])?)?;
        Ok(Self {
            backend,
            map,
            settlements: BTreeMap::new(),
            still: constraints.prescribed_values().to_vec(),
            constraints,
            k,
            min_positive_element_diagonal,
            lumped,
            consistent,
            kg,
            k_free,
            lumped_free,
            consistent_free,
            kg_free,
            pattern,
            forces,
            nodal_forces,
            accepted: vec![0.0; nf],
            trial: vec![0.0; nf],
            kg_reference: vec![0.0; nf],
            has_geometric: elements.iter().any(|e| e.geometric.is_some()),
            geometric_elements: elements
                .iter()
                .map(|e| (e.location.clone(), e.geometric.clone()))
                .collect(),
            geometric_producers: Vec::new(),
            link_load: None,
            link_geometric: None,
            plan: FactorPlan::default(),
        })
    }

    /// Gives a case prescribed displacements of its own, which its factor multiplies.
    ///
    /// They act beside those of the system, which stay in every case. The stiffness does not
    /// change, so every case still shares one factorization. [`Self::solve_cases`] uses them;
    /// to read a solution, call [`Self::settle`] first.
    ///
    /// # Errors
    ///
    /// ENG-E-0003 for a missing case or node; ENG-E-0008 for a nonfinite value; ENG-E-0010 for a
    /// DOF that no support or prescribed displacement of the system holds; ENG-E-0002 for a
    /// repeated DOF.
    pub fn set_settlements(&mut self, case: &CaseRef, moves: &[PrescribedDof]) -> EResult<()> {
        if !self.forces.contains_key(&case.0) {
            return Err(missing_case(case));
        }
        let mut found: Vec<(usize, Real)> = Vec::with_capacity(moves.len());
        for p in moves {
            finite(&[p.value])?;
            let i = self.map.global_index(p.node, p.dof)?.0 as usize;
            let (code, why) = if self.still[i].is_none() {
                (
                    "ENG-E-0010",
                    "is free, so other cases would not hold it: restrain it in a support",
                )
            } else if found.iter().any(|(known, _)| *known == i) {
                ("ENG-E-0002", "is repeated")
            } else {
                found.push((i, p.value));
                continue;
            };
            let mut e = error(
                code,
                format!(
                    "Prescribed displacement of case {}: node {}, DOF {} {why}.",
                    case.0, p.node.0, p.dof
                ),
            );
            e.entities
                .extend([EntityRef::Case(case.0.clone()), EntityRef::Node(p.node)]);
            return Err(e);
        }
        self.settlements.insert(case.0.clone(), found);
        Ok(())
    }

    /// Whether some case has prescribed displacements of its own.
    pub fn has_settlements(&self) -> bool {
        self.settlements.values().any(|moves| !moves.is_empty())
    }

    /// Moves the prescribed DOFs as these cases do together, each with its factor.
    ///
    /// Everything that reads the constraints then sees those displacements: recovery, reactions,
    /// and solutions of the caller. An empty list goes back to those of the system.
    /// ENG-E-0008 for a nonfinite result.
    pub fn settle(&mut self, terms: &[(CaseRef, Real)]) -> EResult<()> {
        if !self.has_settlements() {
            return Ok(());
        }
        let mut values = self.still.clone();
        for (case, factor) in terms {
            for &(i, value) in self.settlements.get(&case.0).into_iter().flatten() {
                let moved = values[i].unwrap_or(0.0) + factor * value;
                finite(&[moved])?;
                values[i] = Some(moved);
            }
        }
        self.constraints.set_values(values);
        Ok(())
    }

    /// Global map; combine global_index with constraints().reduced_index.
    pub fn dof_map(&self) -> &DofMap {
        &self.map
    }
    /// Constant transformation and free/prescribed independent partition.
    pub fn constraints(&self) -> &Constraints {
        &self.constraints
    }
    /// Looks up node/DOF → reduced index; None means prescribed or dependent.
    /// For slaves consult constraints().free_transformation_row().
    /// ENG-E-0003 for a nonexistent node, ENG-E-0011 for an undeclared component.
    pub fn reduced_index(&self, node: NodeId, dof: Dof) -> EResult<Option<DofIndex>> {
        self.constraints
            .reduced_index(self.map.global_index(node, dof)?)
    }
    /// Global CSR stiffness in SI, without eliminating supported DOFs.
    pub fn stiffness(&self) -> &SparseMatrix {
        &self.k
    }
    /// Global CSR mass (kg, kg·m, kg·m²); includes nodal masses.
    pub fn global_mass(&self, kind: MassKind) -> &SparseMatrix {
        match kind {
            MassKind::Lumped => &self.lumped,
            MassKind::Consistent => &self.consistent,
        }
    }

    /// Indicates whether M_ff contains exactly zero rows/columns after supports and MPC.
    /// Uses no tolerances and does not classify a small positive mass as zero.
    pub fn has_massless_dofs(&self, kind: MassKind) -> bool {
        let mass = match kind {
            MassKind::Lumped => &self.lumped_free,
            MassKind::Consistent => &self.consistent_free,
        };
        let Some(lower) = mass.lower() else {
            return mass
                .dense()
                .values()
                .chunks_exact(mass.order().max(1))
                .any(|row| row.iter().all(|&v| v == 0.0));
        };
        let mut present = vec![false; lower.rows()];
        for t in triplets(lower).iter().filter(|t| t.value != 0.0) {
            present[t.row] = true;
            present[t.col] = true;
        }
        present.contains(&false)
    }

    /// Lowest modes of K_ff and M_ff, with the system's own backend.
    /// Both matrices come from global assembly and the partition of free
    /// DOFs. Condenses zero-mass rows with Guyan and recovers complete modes.
    /// Does not modify states; without massless DOFs preserves the original solver.
    /// Propagates diagnostics from `engine_linalg::lowest_modes`, mapping
    /// reduced ENG-E-0006/0014 indices to global node/DOF when provided.
    /// A nonexistent diagnostic index returns ENG-E-0012.
    pub fn lowest_modes(
        &mut self,
        kind: MassKind,
        count: usize,
    ) -> EResult<engine_linalg::LowestModes> {
        self.lowest_modes_with_check(kind, ModeCount::Exactly(count), &mut || Ok(()))
    }

    /// Cooperative modal variant; propagates the control to Guyan and the backend.
    pub fn lowest_modes_with_check(
        &mut self,
        kind: MassKind,
        count: ModeCount,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<engine_linalg::LowestModes> {
        check()?;
        let mass = match kind {
            MassKind::Lumped => &self.lumped_free,
            MassKind::Consistent => &self.consistent_free,
        };
        let mut solve = || -> EResult<engine_linalg::LowestModes> {
            if let Some(spectrum) =
                self.backend
                    .sparse_lowest_modes_with_check(&self.k_free, mass, count, check)?
            {
                return Ok(spectrum);
            }
            if let Some(reduction) = engine_linalg::guyan_condense_with_check(
                &mut self.backend,
                &self.k_free,
                mass,
                check,
            )? {
                let mut spectrum = self
                    .backend
                    .lowest_modes_with_check(&reduction.stiffness, &reduction.mass, count, check)
                    .map_err(|mut e| {
                        for entity in &mut e.entities {
                            if let EntityRef::Dof(d) = entity {
                                if let Some(&original) = reduction.massive().get(d.0 as usize) {
                                    *d = DofIndex(original as u32);
                                }
                            }
                        }
                        e
                    })?;
                spectrum.vectors = reduction.recover_with_check(&spectrum.vectors, check)?;
                Ok(spectrum)
            } else {
                self.backend
                    .lowest_modes_with_check(&self.k_free, mass, count, check)
            }
        };
        solve().map_err(|e| {
            if e.code == "ENG-E-0006" && !e.entities.iter().any(|v| matches!(v, EntityRef::Dof(_)))
            {
                e
            } else {
                self.translate_solver_error(e)
            }
        })
    }

    /// Lowest finite factors of `K_ff φ + λ Kg_ff φ = 0` at the geometric reference.
    ///
    /// Kg is the assembled reference matrix, or the producer evaluation at
    /// [`Self::set_geometric_reference`], without changing accepted or trial
    /// state. The problem is `K φ = λ (−Kg) φ`. With K positive definite, K is the
    /// metric and −Kg may be singular or indefinite: an inclined column, whose axial
    /// direction is in no single row, or a frame with some members in tension.
    /// ENG-E-0010 if fewer than `count` factors are positive.
    ///
    /// If K has mechanisms, −Kg is the metric and must be definite. Its identically
    /// zero rows are condensed with the same Guyan path as zero-mass rows, and a
    /// negative diagonal is ENG-E-0010. The shared solver text says "mass" for the
    /// modal problem; this call replaces that wording and names −Kg. A numerically
    /// zero factor is a mechanism or rigid mode of K, counted in
    /// [`engine_linalg::LowestModes::rigid_mode_count`].
    ///
    /// A zero Kg with `count > 0` is ENG-E-0010. `count = 0` returns an empty
    /// spectrum. Returned λ are ascending. Shapes are orthonormal in −Kg and live in
    /// the free reduced coordinates.
    pub fn buckling_modes(&mut self, count: usize) -> EResult<engine_linalg::LowestModes> {
        self.buckling_modes_with_check(count, &mut || Ok(()))
    }

    /// Cooperative form of [`Self::buckling_modes`].
    pub fn buckling_modes_with_check(
        &mut self,
        count: usize,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<engine_linalg::LowestModes> {
        check()?;
        let k = self.k_free.clone();
        let metric = compression_metric(&self.reduced_geometric_reference()?)?;
        if k.order() != metric.order() {
            return Err(error(
                "ENG-E-0012",
                "Buckling: reduced K and Kg have different orders.",
            ));
        }
        if count == 0 {
            return self
                .backend
                .lowest_modes_with_check(&k, &metric, ModeCount::Exactly(0), check)
                .map_err(|e| self.translate_solver_error(e));
        }
        let entries = metric.lower().map_or_else(Vec::new, triplets);
        if entries.iter().all(|t| t.value == 0.0) {
            return Err(error(
                "ENG-E-0010",
                "Buckling: reference Kg is zero, so K + λ Kg has no finite load factor.",
            )
            .with("limit", "buckling_factors")
            .with("requested_modes", count)
            .with("positive_factors", 0_usize));
        }
        // With K positive definite nothing is asked of −Kg: a direction it does not
        // load, or a member in tension, has no positive factor of its own.
        match self
            .backend
            .lowest_load_factors_with_check(&k, &metric, count, check)
        {
            Ok(Some(spectrum)) => return Ok(spectrum),
            Ok(None) => {}
            Err(e) => return Err(self.translate_solver_error(e)),
        }
        // K has mechanisms: its zero factors are found with −Kg as the metric.
        for t in &entries {
            if t.row == t.col && t.value < 0.0 {
                let i = t.row;
                let mut rejected = error(
                    "ENG-E-0010",
                    "Buckling: -Kg has a negative diagonal. The reference geometric stiffness is not a compression metric (tension-positive N).",
                );
                if let Ok((node, dof)) = self.try_dof_label(DofIndex(i as u32)) {
                    rejected
                        .message
                        .push_str(&format!(" Node {}, DOF {dof}.", node.0));
                    rejected.entities.push(EntityRef::Node(node));
                    if let Some(&global) = self.constraints.free_dofs().get(i) {
                        rejected.entities.push(EntityRef::Dof(global));
                    }
                }
                return Err(rejected);
            }
        }
        let mut solve = || -> EResult<engine_linalg::LowestModes> {
            if let Some(reduction) =
                engine_linalg::guyan_condense_with_check(&mut self.backend, &k, &metric, check)?
            {
                let mut spectrum = self
                    .backend
                    .lowest_modes_with_check(
                        &reduction.stiffness,
                        &reduction.mass,
                        ModeCount::Exactly(count),
                        check,
                    )
                    .map_err(|mut e| {
                        for entity in &mut e.entities {
                            if let EntityRef::Dof(d) = entity {
                                if let Some(&original) = reduction.massive().get(d.0 as usize) {
                                    *d = DofIndex(original as u32);
                                }
                            }
                        }
                        e
                    })?;
                spectrum.vectors = reduction.recover_with_check(&spectrum.vectors, check)?;
                Ok(spectrum)
            } else {
                self.backend
                    .lowest_modes_with_check(&k, &metric, ModeCount::Exactly(count), check)
            }
        };
        solve().map_err(|e| {
            let e = buckling_metric_wording(e);
            if e.code == "ENG-E-0006" && !e.entities.iter().any(|v| matches!(v, EntityRef::Dof(_)))
            {
                e
            } else {
                self.translate_solver_error(e)
            }
        })
    }

    /// Reduced Kg at the geometric reference, without changing accepted or trial state.
    ///
    /// With no producers this is the assembled `Kg_ff`. With producers it is
    /// their evaluation at the reference displacement, reduced by `T_fᵀ Kg T_f`.
    pub fn reduced_geometric_reference(&mut self) -> EResult<SymMatrix> {
        let reference = self.kg_reference.clone();
        let geometric = self.geometric_at(&reference)?;
        if self.geometric_producers.is_empty() && self.link_geometric.is_none() {
            Ok(self.kg_free.clone())
        } else {
            reduced(&mut self.backend, &geometric, &self.constraints)
        }
    }

    /// Static global CSR snapshot received in from_model.
    /// Does not include replacements or evaluations of registered producers;
    /// consult [`SystemView::geometric`] for the current reduced Kg(u).
    pub fn global_geometric(&self) -> &SparseMatrix {
        &self.kg
    }

    /// Evaluates current global Kg at total reduced u, without altering any state.
    /// Includes producers and prescribed values; applies the same reference and
    /// validation rule as [`SystemView::geometric`]. Allows forming Kg_fp u_p and
    /// second-order reactions without losing constrained blocks.
    pub fn geometric_at(&mut self, u: &[Real]) -> EResult<SparseMatrix> {
        let global = self.constraints.expand(u)?;
        if self.has_geometric && u != self.kg_reference.as_slice() {
            return Err(error(
                "ENG-E-0013",
                "A static Kg contribution without a producer requires its reference state.",
            ));
        }
        let own = if self.geometric_producers.is_empty() {
            self.kg.clone()
        } else {
            produced_geometric(
                &mut self.backend,
                self.map.len(),
                &self.geometric_elements,
                &self.geometric_producers,
                &global,
            )?
        };
        self.link_geometric = None;
        let Some(load) = &self.link_load else {
            return Ok(own);
        };
        let internal = multiply(&self.k, &global)?;
        let residual: Vec<_> = internal.iter().zip(load).map(|(k, f)| k - f).collect();
        let arms = self
            .constraints
            .ties()
            .geometric(&self.constraints.carry(&residual)?);
        if arms.is_empty() {
            return Ok(own);
        }
        let mut entries = arms.clone();
        for row in 0..own.rows() {
            for p in own.row_offsets()[row]..own.row_offsets()[row + 1] {
                entries.push(engine_linalg::Triplet {
                    row,
                    col: own.column_indices()[p],
                    value: own.values()[p],
                });
            }
        }
        let n = self.map.len();
        self.link_geometric = Some(SparseMatrix::from_triplets(n, n, &arms)?);
        SparseMatrix::from_triplets(n, n, &entries)
    }

    /// Loads that act in the state for which Kg is evaluated, N and N·m in every global DOF: with
    /// them, Kg counts how the forces of the rigid links turn with their arms. Without links it
    /// does nothing. ENG-E-0010 for size.
    pub fn set_link_load(&mut self, load: Vec<Real>) -> EResult<()> {
        size(load.len(), self.map.len())?;
        finite(&load)?;
        self.link_load = (!self.constraints.links().is_empty()).then_some(load);
        Ok(())
    }

    /// Forces of the floors and rigid links; `None` without links, when
    /// [`Self::diaphragm_forces_of`] gives them all. `second_order` says whether `stiffness`
    /// has the last Kg of [`Self::geometric_at`].
    /// Propagates expansion, size, and product errors.
    pub fn tie_forces_of(
        &self,
        stiffness: &SparseMatrix,
        u_free: &[Real],
        force: &[Real],
        second_order: bool,
    ) -> EResult<Option<TieForces>> {
        if self.constraints.links().is_empty() {
            return Ok(None);
        }
        let u = self.constraints.expand(u_free)?;
        let internal = multiply(stiffness, &u)?;
        size(force.len(), internal.len())?;
        let residual: Vec<_> = internal.iter().zip(force).map(|(k, f)| k - f).collect();
        let carried = self.constraints.carry(&residual)?;
        let mut actions = self.constraints.ties().actions(&carried);
        // The turned arms: the moment is on the master, but in no element.
        if let Some(turned) = self.link_geometric.as_ref().filter(|_| second_order) {
            for (action, moment) in actions.iter_mut().zip(multiply(turned, &u)?) {
                *action -= moment;
            }
        }
        finite(&actions)?;
        Ok(Some(TieForces {
            actions,
            links: self.link_forces(&carried)?,
        }))
    }

    /// Force and moment of each rigid link on each of its slaves, link by link and in their
    /// order, from the forces of [`Constraints::carry`].
    /// ENG-E-0010 for size.
    pub fn link_forces(&self, carried: &[Real]) -> EResult<Vec<[Real; 6]>> {
        size(carried.len(), self.map.len())?;
        let mut all = Vec::new();
        for link in self.constraints.links() {
            for &slave in &link.slaves {
                let mut values = [0.0; 6];
                for &dof in &link.dofs {
                    values[dof.index()] = carried[self.map.global_index(slave, dof)?.0 as usize];
                }
                all.push(values);
            }
        }
        Ok(all)
    }

    /// Constant K_ff; neither evaluates nor modifies trial states.
    pub fn reduced_stiffness(&self) -> &SymMatrix {
        &self.k_free
    }

    /// Factorizes a reduced stiffness of the same order through the internal backend.
    /// Maps mechanisms to node/DOF as [`Self::solve`]; ENG-E-0010 for incorrect
    /// order. Does not regularize or commit states; preserves factor inertia.
    pub fn factorize_reduced(&mut self, matrix: &SymMatrix) -> EResult<Box<dyn SymFactorization>> {
        self.factorize_reduced_with_check(matrix, &mut || Ok(()))
    }

    /// Cooperative reduced factorization, without committing state.
    pub fn factorize_reduced_with_check(
        &mut self,
        matrix: &SymMatrix,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Box<dyn SymFactorization>> {
        size(matrix.order(), self.n_free_dofs())?;
        self.backend
            .factorize_with_check(matrix, check)
            .map_err(|e| self.translate_solver_error(e))
    }

    /// [`Self::factorize_reduced_with_check`] that keeps the order of the elimination for the
    /// next tangent with the same pattern. The result does not change.
    pub fn factorize_tangent(
        &mut self,
        tangent: &SymMatrix,
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Box<dyn SymFactorization>> {
        size(tangent.order(), self.n_free_dofs())?;
        self.backend
            .factorize_planned(tangent, &mut self.plan, check)
            .map_err(|e| self.translate_solver_error(e))
    }

    /// Factorizes the stored reduced stiffness `K_ff` once.
    ///
    /// Later solves reuse the factor. Maps mechanisms as [`Self::solve`].
    /// Does not regularize or commit state.
    pub fn factorize_free(&mut self) -> EResult<Box<dyn SymFactorization>> {
        let factorized = self
            .backend
            .factorize_with_check(&self.k_free, &mut || Ok(()));
        factorized.map_err(|e| self.translate_solver_error(e))
    }

    /// Declares the reduced state u (m/rad) at which static Kg was evaluated.
    ///
    /// Default is u = 0. If any Kg contribution remains without a producer,
    /// [`SystemView::geometric`] only accepts that exact reference, even if
    /// Kg(ref) is zero; another u yields ENG-E-0013. Producers do not depend on
    /// this restriction. Without any contribution, Kg=0 for any valid u.
    /// ENG-E-0010 for size; ENG-E-0008 for nonfinite values.
    pub fn set_geometric_reference(&mut self, u: &[Real]) -> EResult<()> {
        size(u.len(), self.n_free_dofs())?;
        finite(u)?;
        self.kg_reference = u.to_vec();
        Ok(())
    }

    /// Atomically replaces the entire Kg(u) producer registry.
    ///
    /// Identity is location with exact equality, including its order. A
    /// producer replaces the static Kg of the single contribution with that location,
    /// even if it was None. Without a match it adds an independent block.
    /// Two producers with the same location or a match with several
    /// contributions are ambiguous and yield ENG-E-0002. Permutations are not matched.
    /// An empty registry restores all original static contributions.
    ///
    /// Validates locations and evaluates at the expanded reference with u_p to
    /// validate sizes, finiteness, and exact symmetry through assemble_matrix. Revalidates
    /// matrices at each geometric(u). Propagates evaluator errors;
    /// ENG-E-0010 for location/size/asymmetry, ENG-E-0008 for nonfinite values.
    /// Extends the pattern with all pairs of free DOFs of each producer,
    /// including zeros. Preserves output, registry, and trial on any error.
    pub fn set_geometric_producers(&mut self, producers: Vec<GeometricProducer>) -> EResult<()> {
        let mut seen = BTreeSet::new();
        for p in &producers {
            location(self.map.len(), &p.location)?;
            if !seen.insert(p.location.clone())
                || self
                    .geometric_elements
                    .iter()
                    .filter(|(indices, _)| *indices == p.location)
                    .count()
                    > 1
            {
                return Err(error(
                    "ENG-E-0002",
                    "Ambiguous geometric producer location.",
                ));
            }
        }
        let global = self.constraints.expand(&self.kg_reference)?;
        let kg = produced_geometric(
            &mut self.backend,
            self.map.len(),
            &self.geometric_elements,
            &producers,
            &global,
        )?;
        let kg_free = reduced(&mut self.backend, &kg, &self.constraints)?;
        let pattern = SparsityPattern::union(
            self.n_free_dofs(),
            &[
                &self.k_free,
                &self.lumped_free,
                &self.consistent_free,
                &self.kg_free,
                &kg_free,
            ],
        )?;
        self.has_geometric = self.geometric_elements.iter().any(|(indices, matrix)| {
            matrix.is_some() && !producers.iter().any(|p| p.location == *indices)
        });
        self.geometric_producers = producers;
        self.pattern = pattern;
        Ok(())
    }
    /// Node/DOF label for a reduced index, without panic: ENG-E-0010 if d ≥ n.
    pub fn try_dof_label(&self, d: DofIndex) -> EResult<(NodeId, Dof)> {
        match self.constraints.free_dofs().get(d.0 as usize) {
            Some(&global) => self.map.label(global),
            None => {
                let mut e = error("ENG-E-0010", "Reduced index is out of range.");
                e.entities.push(EntityRef::Dof(d));
                Err(e)
            }
        }
    }
    /// Last committed reduced displacement, in m/rad.
    pub fn accepted_displacement(&self) -> &[Real] {
        &self.accepted
    }
    /// Last successfully evaluated reduced displacement, in m/rad.
    pub fn trial_displacement(&self) -> &[Real] {
        &self.trial
    }

    /// Global linear internal force K u, including constant prescribed values.
    /// Does not modify committed or trial displacements.
    pub fn global_internal_force(&self, free: &[Real]) -> EResult<Vec<Real>> {
        multiply(&self.k, &self.constraints.expand(free)?)
    }

    /// Adds variable element tangents to K and extracts the ff partition.
    /// Blocks are additional contributions: they must not be duplicated in from_model.
    /// Validates location, size, finiteness, and symmetry as assemble_matrix does.
    /// Prescribed values enter internal force by evaluating TOTAL u;
    /// their correction is zero and no K_fp Δu_p term is added to the RHS.
    pub fn tangent_with_blocks(&mut self, blocks: &[(&[DofIndex], &DMat)]) -> EResult<SymMatrix> {
        let extra = assemble_matrix(&mut self.backend, self.map.len(), blocks)?;
        let mut entries = triplets(&self.k);
        entries.extend(triplets(&extra));
        let global = self
            .backend
            .assemble(self.map.len(), self.map.len(), &entries)?;
        reduced(&mut self.backend, &global, &self.constraints)
    }

    /// Solves a reduced correction with ONE tangent factorization.
    /// Without regularization, acceptance, or trial modification. Maps
    /// ENG-E-0006 to node/DOF as solve does; rejects nonfinite values and sizes.
    pub fn solve_correction(
        &mut self,
        tangent: &SymMatrix,
        residual: &[Real],
    ) -> EResult<Vec<Real>> {
        self.solve_correction_with_check(tangent, residual, &mut || Ok(()))
    }

    /// Cooperative correction; checks during backend factorization.
    pub fn solve_correction_with_check(
        &mut self,
        tangent: &SymMatrix,
        residual: &[Real],
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Vec<Real>> {
        let [correction] = self.solve_corrections_with_check(tangent, [residual], check)?;
        Ok(correction)
    }

    /// Several reduced right-hand sides with ONE tangent factorization.
    /// Errors as in [`Self::solve_correction`].
    pub fn solve_corrections_with_check<const N: usize>(
        &mut self,
        tangent: &SymMatrix,
        residuals: [&[Real]; N],
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<[Vec<Real>; N]> {
        check()?;
        let n = self.n_free_dofs();
        size(tangent.order(), n)?;
        for residual in residuals {
            size(residual.len(), n)?;
            finite(residual)?;
        }
        let rows = (0..n).flat_map(|row| residuals.map(|residual| residual[row]));
        let rhs = DMat::new(n, N, rows.collect())?;
        let factorization = self.factorize_tangent(tangent, check)?;
        let solution = factorization
            .solve_with_check(&rhs, check)
            .map_err(|e| self.translate_solver_error(e))?;
        size(solution.rows(), n)?;
        size(solution.cols(), N)?;
        finite(solution.values())?;
        Ok(std::array::from_fn(|column| {
            let values = solution.values().iter().skip(column);
            values.step_by(N).copied().collect()
        }))
    }

    /// Physical global case forces factor F (N/N·m), including supports.
    /// ENG-E-0003 for a missing case; ENG-E-0008 for a nonfinite factor/result.
    pub fn global_force(&self, case: &CaseRef, factor: Real) -> EResult<Vec<Real>> {
        finite(&[factor])?;
        let force = self.forces.get(&case.0).ok_or_else(|| missing_case(case))?;
        let result: Vec<_> = force.iter().map(|v| v * factor).collect();
        finite(&result)?;
        Ok(result)
    }

    /// Explicit nodal loads from the model, without equivalent span loads.
    /// Same global order and N/N·m units as [`Self::global_force`]. They are
    /// preserved during assembly to check postprocessing equilibrium.
    /// ENG-E-0003 for a missing case; ENG-E-0008 for a nonfinite factor/result.
    pub fn global_nodal_force(&self, case: &CaseRef, factor: Real) -> EResult<Vec<Real>> {
        finite(&[factor])?;
        let force = self
            .nodal_forces
            .get(&case.0)
            .ok_or_else(|| missing_case(case))?;
        let result: Vec<_> = force.iter().map(|v| v * factor).collect();
        finite(&result)?;
        Ok(result)
    }

    /// Direct RHS: T_fᵀ(factor F − K u_0) (N/N·m).
    /// u_p is not scaled by factor; errors preserve the system.
    pub fn reduced_rhs(&self, case: &CaseRef, factor: Real) -> EResult<Vec<Real>> {
        let force = self.global_force(case, factor)?;
        let shift = multiply(
            &self.k,
            &self.constraints.expand(&vec![0.0; self.n_free_dofs()])?,
        )?;
        let residual: Vec<_> = force.iter().zip(shift).map(|(f, k)| f - k).collect();
        self.constraints.project_force(&residual)
    }

    /// Solves (T_fᵀ K T_f) q_f = RHS through the backend, without committing the result.
    ///
    /// Convenience for linear problems; this is not an analysis/1 method.
    /// Maps reduced ENG-E-0006 indices to a global index, node entity,
    /// and DOF label in message. The pivot identifies part of the mechanism,
    /// not all its motions. ENG-E-0012 if the backend reports an invalid index.
    pub fn solve(&mut self, case: &CaseRef, factor: Real) -> EResult<Vec<Real>> {
        let rhs = DMat::new(self.n_free_dofs(), 1, self.reduced_rhs(case, factor)?)?;
        let factorization = self
            .backend
            .factorize(&self.k_free)
            .map_err(|e| self.translate_solver_error(e))?;
        let solution = factorization
            .solve(&rhs)
            .map_err(|e| self.translate_solver_error(e))?;
        size(solution.rows(), self.n_free_dofs())?;
        size(solution.cols(), 1)?;
        finite(solution.values())?;
        Ok(solution.values().to_vec())
    }

    /// Solves several cases with ONE factorization of K_red = T_fᵀ K T_f.
    ///
    /// Preserves input order and neither commits nor modifies trials. Each RHS
    /// is `T_fᵀ(factor F − K u_0)`: prescribed values of the system are not scaled, and those of
    /// [`Self::set_settlements`] are. Validates all
    /// cases before factorization. ENG-E-0010 for an empty list or duplicate
    /// names; ENG-E-0003 for a missing case; ENG-E-0008 for nonfinite values.
    /// Maps backend errors as [`Self::solve`] does, including
    /// ENG-E-0006 mechanisms with node/DOF and ENG-E-0012 invalid diagnostics.
    /// Returns free independent displacements, as [`Self::solve`] does.
    /// [`Constraints::expand`] recovers dependent and prescribed DOFs through
    /// `u = T_f q_f + u_0`. Without diaphragms this equals `factor F_f − K_fp u_p`.
    pub fn solve_cases(&mut self, cases: &[(CaseRef, Real)]) -> EResult<Vec<Vec<Real>>> {
        self.solve_cases_with_check(cases, &mut || Ok(()))
    }

    /// Cooperative case solve; preserves a single factorization and its order.
    pub fn solve_cases_with_check(
        &mut self,
        cases: &[(CaseRef, Real)],
        check: &mut dyn FnMut() -> EResult<()>,
    ) -> EResult<Vec<Vec<Real>>> {
        check()?;
        if cases.is_empty() {
            return Err(error("ENG-E-0010", "Empty case list."));
        }
        let mut names = BTreeSet::new();
        for (case, _) in cases {
            check()?;
            if !names.insert(&case.0) {
                return Err(error("ENG-E-0010", "Duplicate case in analysis."));
            }
        }
        let mut rhs = Vec::with_capacity(cases.len());
        for case in cases {
            check()?;
            self.settle(std::slice::from_ref(case))?;
            rhs.push(self.reduced_rhs(&case.0, case.1));
        }
        self.settle(&[])?;
        let rhs = rhs
            .into_iter()
            .map(|rhs| DMat::new(self.n_free_dofs(), 1, rhs?))
            .collect::<EResult<Vec<_>>>()?;
        let factorization = self
            .backend
            .factorize_with_check(&self.k_free, check)
            .map_err(|e| self.translate_solver_error(e))?;
        rhs.iter()
            .map(|rhs| {
                check()?;
                let solution = factorization
                    .solve_with_check(rhs, check)
                    .map_err(|e| self.translate_solver_error(e))?;
                size(solution.rows(), self.n_free_dofs())?;
                size(solution.cols(), 1)?;
                finite(solution.values())?;
                Ok(solution.values().to_vec())
            })
            .collect()
    }

    /// Recovers R = (Tᵀ(Ku − factor F))_p at every prescribed independent DOF:
    /// those constrained by supports and those with imposed displacement (settlement).
    /// Includes force transferred by slaves to a prescribed master.
    /// Without diaphragms this equals K_pf u_f + K_pp u_p − factor F_p.
    /// There is no support reaction at a free or dependent DOF. Stable global order; units
    /// N/N·m. Neither commits nor modifies trials. Includes loads applied
    /// directly to prescribed DOFs.
    pub fn reactions(
        &self,
        u_free: &[Real],
        case: &CaseRef,
        factor: Real,
    ) -> EResult<Vec<Reaction>> {
        self.reactions_of(&self.k, u_free, &self.global_force(case, factor)?)
    }

    /// Same reactions for another global stiffness, such as K + Kg, and its global force.
    pub fn reactions_of(
        &self,
        stiffness: &SparseMatrix,
        u_free: &[Real],
        force: &[Real],
    ) -> EResult<Vec<Reaction>> {
        reactions::recover(&self.map, &self.constraints, stiffness, u_free, force)
    }

    /// Recovers actions of each diaphragm on slaves and master.
    /// Signs and moment transfer documented in DiaphragmForces.
    /// Propagates expansion, force, and product errors (0003/0008/0010).
    pub fn diaphragm_forces(
        &self,
        u_free: &[Real],
        case: &CaseRef,
        factor: Real,
    ) -> EResult<Vec<DiaphragmForces>> {
        self.diaphragm_forces_of(&self.k, u_free, &self.global_force(case, factor)?)
    }

    /// Same actions for another global stiffness, such as K + Kg, and its global force.
    pub fn diaphragm_forces_of(
        &self,
        stiffness: &SparseMatrix,
        u_free: &[Real],
        force: &[Real],
    ) -> EResult<Vec<DiaphragmForces>> {
        size(force.len(), self.map.len())?;
        let u = self.constraints.expand(u_free)?;
        let internal = multiply(stiffness, &u)?;
        let residual: Vec<_> = internal.iter().zip(force).map(|(k, f)| k - f).collect();
        finite(&residual)?;
        // What a slave of a floor brings from its own links.
        let residual = self.constraints.carry(&residual)?;
        let mut result = Vec::new();
        for d in self.constraints.diaphragms() {
            let (_, origin) = self.map.geometry(d.master)?;
            let mut master = [0.0; 3];
            let mut slaves = Vec::new();
            for &node in &d.slaves {
                let (_, coords) = self.map.geometry(node)?;
                let mut values = [0.0; 3];
                for (i, dof) in [Dof::Ux, Dof::Uy, Dof::Rz].into_iter().enumerate() {
                    values[i] = residual[self.map.global_index(node, dof)?.0 as usize];
                }
                master[0] -= values[0];
                master[1] -= values[1];
                master[2] -= values[2] + (coords[0] - origin[0]) * values[1]
                    - (coords[1] - origin[1]) * values[0];
                slaves.push(DiaphragmNodalForce { node, values });
            }
            finite(&master)?;
            result.push(DiaphragmForces {
                master: DiaphragmNodalForce {
                    node: d.master,
                    values: master,
                },
                slaves,
            });
        }
        Ok(result)
    }

    fn evaluate(&self, u: &[Real]) -> EResult<Vec<Real>> {
        let global = self.constraints.expand(u)?;
        let internal = multiply(&self.k, &global)?;
        self.constraints.project_force(&internal)
    }

    fn translate_solver_error(&self, mut e: EngineError) -> EngineError {
        if e.code != "ENG-E-0006" && e.code != "ENG-E-0014" {
            return e;
        }
        let mut entities = Vec::new();
        let mut translated = false;
        let mut free_dof = None;
        for entity in &e.entities {
            if let EntityRef::Dof(d) = entity {
                let Some(&global) = self.constraints.free_dofs().get(d.0 as usize) else {
                    return error("ENG-E-0012", "Solver reported a nonexistent reduced DOF.");
                };
                let Ok((node, dof)) = self.map.label(global) else {
                    return error("ENG-E-0012", "Solver reported a nonexistent global DOF.");
                };
                if e.code == "ENG-E-0006" {
                    let g = global.0 as usize;
                    let contribution = self.min_positive_element_diagonal[g];
                    // Compare element contributions with the original global K
                    // diagonal, before constraint transformations. The constant
                    // equals the reference pivot one, but it is applied to the raw
                    // ratio c/|K_gg|, not to the balanced pivot (see ENG-VAL-039 H4).
                    let diagonal = (self.k.row_offsets()[g]..self.k.row_offsets()[g + 1])
                        .find(|&p| self.k.column_indices()[p] == g)
                        .map_or(0.0, |p| self.k.values()[p]);
                    let tolerance = 64.0 * f64::EPSILON * self.k_free.order().max(1) as Real;
                    if contribution > 0.0 && contribution <= tolerance * diagonal.abs() {
                        let mut ill_conditioned = error(
                            "ENG-E-0010",
                            format!(
                                "Ill-conditioned stiffness: element stiffness {contribution:e} at node {}, DOF {dof} (global {}) is below f64 resolution of the assembled diagonal {diagonal:e} (contrast {:e}); the system is not a mechanism. Reduce the stiffness contrast.",
                                node.0,
                                global.0,
                                contribution / diagonal,
                            ),
                        );
                        ill_conditioned.entities =
                            vec![EntityRef::Node(node), EntityRef::Dof(global)];
                        return ill_conditioned;
                    }
                }
                e.message.push_str(&format!(
                    " Node {}, DOF {dof} (global {}).",
                    node.0, global.0
                ));
                entities.extend([EntityRef::Node(node), EntityRef::Dof(global)]);
                free_dof = Some(dof);
                translated = true;
            } else {
                entities.push(entity.clone());
            }
        }
        if !translated {
            return error("ENG-E-0012", "Solver omitted the mechanism index.");
        }
        e.entities = entities;
        // Without mass there is no movement to name.
        match free_dof.filter(|_| !e.message.starts_with("Mass Cholesky")) {
            Some(dof) => e.with("limit", "free_movement").with("dof", dof.label()),
            None => e,
        }
    }
}

/// Replaces modal mass wording on the buckling path.
///
/// The shared Guyan and Cholesky sentences stay as they are for modal
/// analysis. Buckling uses the same routines with metric −Kg, so only this
/// call rewrites the text. Codes, entities, and the eigenvalue path are
/// unchanged. A stiffness singularity that does not name mass is left as the
/// solver wrote it.
fn buckling_metric_wording(mut error: EngineError) -> EngineError {
    if error.code != "ENG-E-0006" && error.code != "ENG-E-0010" && error.code != "ENG-E-0014" {
        return error;
    }
    let message = error.message.clone();
    let rewritten = if let Some(rest) = message.strip_prefix("Guyan: negative mass") {
        format!("Buckling: negative diagonal of -Kg{rest}")
    } else if let Some(rest) = message.strip_prefix("Guyan: no free DOFs with mass remain") {
        format!("Buckling: no free DOF remains with a nonzero row of -Kg{rest}")
    } else if let Some(rest) =
        message.strip_prefix("Guyan: massless mechanism; Kss is singular or not positive definite")
    {
        format!(
            "Buckling: DOFs with a zero row of -Kg have singular or non-positive-definite Kss{rest}"
        )
    } else if let Some(rest) = message.strip_prefix("Mass Cholesky: numerically insufficient pivot")
    {
        format!("Buckling: -Kg has a numerically insufficient pivot{rest}")
    } else if let Some(rest) = message.strip_prefix("Mass Cholesky: mass is not positive definite")
    {
        format!("Buckling: -Kg is not positive definite{rest}")
    } else {
        return error;
    };
    error.message = rewritten;
    error
}

fn compression_metric(kg: &SymMatrix) -> EResult<SymMatrix> {
    let n = kg.order();
    let lower = kg
        .lower()
        .ok_or_else(|| error("ENG-E-0012", "Buckling: reduced Kg is not stored sparse."))?;
    let mut entries = triplets(lower);
    entries.iter_mut().for_each(|t| t.value = -t.value);
    SymMatrix::from_lower(SparseMatrix::from_triplets(n, n, &entries)?)
}

impl<B: LinAlgBackend> SystemView for LinearSystem<B> {
    fn n_free_dofs(&self) -> usize {
        self.constraints.free_dofs().len()
    }
    fn pattern(&self) -> &SparsityPattern {
        &self.pattern
    }
    fn tangent(&mut self, u: &[Real], out: &mut SymMatrix) -> EResult<()> {
        size(out.order(), self.n_free_dofs())?;
        self.evaluate(u)?;
        *out = self.k_free.clone();
        self.trial = u.to_vec();
        Ok(())
    }
    fn internal_force(&mut self, u: &[Real], out: &mut [Real]) -> EResult<()> {
        size(out.len(), self.n_free_dofs())?;
        let force = self.evaluate(u)?;
        out.copy_from_slice(&force);
        self.trial = u.to_vec();
        Ok(())
    }
    fn mass(&mut self, kind: MassKind, out: &mut SymMatrix) -> EResult<()> {
        size(out.order(), self.n_free_dofs())?;
        *out = match kind {
            MassKind::Lumped => self.lumped_free.clone(),
            MassKind::Consistent => self.consistent_free.clone(),
        };
        Ok(())
    }
    fn geometric(&mut self, u: &[Real], out: &mut SymMatrix) -> EResult<()> {
        size(out.order(), self.n_free_dofs())?;
        let kg = self.geometric_at(u)?;
        let result = if self.geometric_producers.is_empty() {
            self.kg_free.clone()
        } else {
            reduced(&mut self.backend, &kg, &self.constraints)?
        };
        *out = result;
        self.trial = u.to_vec();
        Ok(())
    }
    fn external_force(&self, case: &CaseRef, factor: Real, out: &mut [Real]) -> EResult<()> {
        size(out.len(), self.n_free_dofs())?;
        let force = self.global_force(case, factor)?;
        let reduced = self.constraints.project_force(&force)?;
        out.copy_from_slice(&reduced);
        Ok(())
    }
    fn accept(&mut self, u: &[Real]) -> EResult<()> {
        self.evaluate(u)?;
        self.accepted = u.to_vec();
        self.trial = u.to_vec();
        Ok(())
    }
    fn rollback(&mut self) {
        self.trial.clone_from(&self.accepted);
    }
    /// Contract precondition: d < n. The trait cannot return an error; use
    /// [`LinearSystem::try_dof_label`] for untrusted inputs. If the
    /// precondition is violated, returns the sentinel (NodeId(0), Ux), without panic.
    fn dof_label(&self, d: DofIndex) -> (NodeId, Dof) {
        match self.try_dof_label(d) {
            Ok(label) => label,
            // The trait has no error channel. Sentinel for a call
            // outside the contract; try_dof_label returns ENG-E-0010.
            Err(_) => (NodeId(0), Dof::Ux),
        }
    }
}

#[cfg(test)]
mod buckling_wording_tests {
    use super::buckling_metric_wording;
    use engine_core::{DofIndex, EngineError, EntityRef};

    fn wording(code: &'static str, message: &str) -> EngineError {
        let mut error = EngineError::new(code, message);
        error.entities.push(EntityRef::Dof(DofIndex(3)));
        buckling_metric_wording(error)
    }

    #[test]
    fn shared_mass_sentences_name_geometric_metric() {
        let negative = wording(
            "ENG-E-0006",
            "Guyan: negative mass: singular pivot at DOF 3.",
        );
        assert_eq!(negative.code, "ENG-E-0006");
        assert_eq!(
            negative.message,
            "Buckling: negative diagonal of -Kg: singular pivot at DOF 3."
        );
        let absent = wording(
            "ENG-E-0006",
            "Guyan: no free DOFs with mass remain: singular pivot at DOF 3.",
        );
        assert_eq!(
            absent.message,
            "Buckling: no free DOF remains with a nonzero row of -Kg: singular pivot at DOF 3."
        );
        let pivot = wording(
            "ENG-E-0006",
            "Mass Cholesky: numerically insufficient pivot: singular pivot at DOF 3.",
        );
        assert_eq!(
            pivot.message,
            "Buckling: -Kg has a numerically insufficient pivot: singular pivot at DOF 3."
        );
        let condensed = wording(
            "ENG-E-0014",
            "Guyan: massless mechanism; Kss is singular or not positive definite, DOF block 3.",
        );
        assert_eq!(condensed.code, "ENG-E-0014");
        assert_eq!(
            condensed.message,
            "Buckling: DOFs with a zero row of -Kg have singular or non-positive-definite Kss, DOF block 3."
        );
        let indefinite = wording(
            "ENG-E-0010",
            "Mass Cholesky: mass is not positive definite, DOF 3.",
        );
        assert_eq!(indefinite.code, "ENG-E-0010");
        assert_eq!(
            indefinite.message,
            "Buckling: -Kg is not positive definite, DOF 3."
        );
        for error in [&negative, &absent, &pivot, &condensed, &indefinite] {
            assert!(!error.message.to_ascii_lowercase().contains("mass"));
            assert!(matches!(
                error.entities.as_slice(),
                [EntityRef::Dof(DofIndex(index))] if *index == 3
            ));
        }
    }

    #[test]
    fn stiffness_singularity_stays_unchanged() {
        let singular = wording("ENG-E-0006", "Reference LDLᵀ: singular pivot at DOF 0.");
        assert_eq!(singular.code, "ENG-E-0006");
        assert_eq!(singular.message, "Reference LDLᵀ: singular pivot at DOF 0.");
    }
}
