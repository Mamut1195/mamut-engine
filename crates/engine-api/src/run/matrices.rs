//! `matrices`: the equations of a model, whole or of one of its pieces, to look at them and to
//! follow a calculation by hand. They are those that `run` solves, from the same assembly.
use super::*;
use crate::concrete_line::{cross, unit};
use crate::input::Object;
use engine_assembly::GeometricProducer;
use engine_contracts::SurfaceElement;
use engine_core::DofIndex;
use engine_linalg::{DMat, SparseMatrix};
use engine_model::LoadCase;
use serde::Deserialize;

const DOCUMENT: &str = "matrices/1";

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    #[serde(default)]
    matrix: Kind,
    #[serde(default)]
    part: Option<Part>,
    /// Only the unknowns, after the supports and the ties.
    #[serde(default)]
    free: bool,
    #[serde(default)]
    loads: bool,
}

#[derive(Clone, Copy, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    #[default]
    Stiffness,
    Mass,
    Geometric,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Part {
    Member(u32),
    Shell(u32),
    /// Position in the mesh of `solids`, from zero.
    Cell(usize),
}

/// The equations of an engine-input/1 model, as a `matrices/1` document.
///
/// `selection` is a JSON object, and all its fields are optional: `matrix` (`stiffness`, `mass`,
/// or `geometric`), `part` (`{"member": id}`, `{"shell": id}`, or `{"cell": position}`; without
/// it, the whole model), `free` for the equations that are solved, without supports and tied
/// displacements, and `loads` for the forces of each case.
///
/// It accepts linear models of `linearStatic`, `pDelta`, `buckling.linear`, `modal`,
/// `responseSpectrum`, and `solids`; another one is `unsupported`. The mass is that of the last
/// two that have it, and the geometric stiffness, that of the axial forces of the reference case
/// of `pDelta` and `buckling.linear`. Cancellation is checked between stages.
pub fn matrices(input_json: &str, selection: &str, cancel: &CancelToken) -> Outcome {
    let mut document = json!({"schema": DOCUMENT, "engine_version": env!("CARGO_PKG_VERSION"),
        "input_sha256": null, "diagnostics": []});
    let status = match collect(input_json, selection, cancel, &mut document) {
        Ok(found) => {
            for (key, value) in found {
                document[key] = value;
            }
            completed_status(&document)
        }
        Err(Failure(status, diagnostics)) => {
            for found in diagnostics {
                push_diagnostic(&mut document, found);
            }
            status
        }
    };
    document["status"] = json!(status);
    match crate::json::canonicalize(&mut document) {
        Ok(document) => Outcome { status, document },
        // Without the entries, which are what could not be written.
        Err(_) => Outcome {
            status: Status::InternalError,
            document: json!({"schema": DOCUMENT, "engine_version": env!("CARGO_PKG_VERSION"),
                "input_sha256": null, "status": Status::InternalError, "diagnostics": [{
                    "code": "ENG-E-0012", "severity": "error", "entities": [], "hint": null,
                    "cause": "matrices: the document could not be written."}]})
            .to_string(),
        },
    }
}

type Found = Vec<(&'static str, Value)>;

fn unsupported(cause: &str) -> Failure {
    EngineError::new("ENG-E-0013", cause).into()
}

fn collect(
    input_json: &str,
    selection: &str,
    cancel: &CancelToken,
    document: &mut Value,
) -> Result<Found, Failure> {
    cancel.check()?;
    let selection: Selection = serde_json::from_value(crate::json::parse(selection)?)
        .map_err(|e| ApiError::InvalidInput(format!("selection: {e}")))?;
    let value = crate::json::parse(input_json)?;
    document["input_sha256"] = json!(crate::fingerprint_value(&value)?);
    let schema = value.get("schema").and_then(Value::as_str);
    let schema = schema.ok_or_else(|| ApiError::InvalidInput("schema is required".into()))?;
    if schema != "engine-input/1" {
        return Err(ApiError::UnsupportedSchema(schema.into()).into());
    }
    if semi_rigid::wanted(&value) {
        return Err(unsupported(
            "matrices: the stiffness of semi-rigid joints changes with their forces; give the ends their springs instead.",
        ));
    }
    let mut execution = input::decode(value)?;
    if let Some(found) = advanced::single_analysis_diagnostic(&execution) {
        return Err(Failure(Status::Invalid, vec![found]));
    }
    crate::methods::resolve(
        execution.methods[0],
        crate::methods::INPUT_CONTRACT,
        execution.allow_experimental,
    )?;
    document["diagnostics"] = json!(accepted(&execution)?);
    if selection.part.is_some() && selection.free {
        return Err(ApiError::InvalidInput(
            "selection: `free` is of the whole model; a part has all its displacements".into(),
        )
        .into());
    }
    let mut found: Found = vec![("matrix", json!(selection.matrix))];
    if let Some(part) = selection.part {
        found.push(("part", json!(part)));
    }
    found.push(("free", json!(selection.free)));
    let more = match execution.analyses.first() {
        Some(Analysis::Solids {
            options: Object(options),
        }) => solid(options, &selection, cancel)?,
        Some(
            Analysis::LinearStatic {}
            | Analysis::PDelta { .. }
            | Analysis::Buckling { .. }
            | Analysis::Modal { .. }
            | Analysis::Spectrum { .. },
        ) => structure(&mut execution, &selection, cancel, document)?,
        _ => {
            return Err(unsupported(
                "matrices accepts linearStatic, pDelta, buckling.linear, modal, responseSpectrum, and solids.",
            ))
        }
    };
    found.extend(more);
    Ok(found)
}

/// Rows and columns of the entries of a matrix, from zero. A symmetric one has only its lower
/// triangle, and exact zeros are left out.
#[derive(Default)]
struct Entries {
    rows: Vec<usize>,
    cols: Vec<usize>,
    values: Vec<f64>,
}

impl Entries {
    fn push(&mut self, row: usize, col: usize, value: f64) {
        if value != 0.0 {
            self.rows.push(row);
            self.cols.push(col);
            self.values.push(value);
        }
    }

    fn lower(m: &DMat) -> Self {
        let mut out = Self::default();
        for (row, values) in m.values().chunks_exact(m.cols().max(1)).enumerate() {
            for (col, &value) in values.iter().enumerate().take(row + 1) {
                out.push(row, col, value);
            }
        }
        out
    }

    fn sparse(m: &SparseMatrix) -> Self {
        let mut out = Self::default();
        for row in 0..m.rows() {
            for p in m.row_offsets()[row]..m.row_offsets()[row + 1] {
                let col = m.column_indices()[p];
                if col <= row {
                    out.push(row, col, m.values()[p]);
                }
            }
        }
        out
    }

    fn json(self) -> Value {
        json!({"rows": self.rows, "cols": self.cols, "values": self.values})
    }
}

/// What the whole model and every part have.
fn equations(entries: Entries, dofs: Vec<Value>) -> Found {
    vec![
        ("order", json!(dofs.len())),
        ("dofs", Value::Array(dofs)),
        ("entries", entries.json()),
    ]
}

fn load(case: &str, values: &[f64]) -> Value {
    json!({"case": case, "values": values})
}

fn structure(
    execution: &mut input::Execution,
    selection: &Selection,
    cancel: &CancelToken,
    document: &mut Value,
) -> Result<Found, Failure> {
    if !execution.struts.is_empty() {
        return Err(unsupported(
            "matrices: the diagonals of `model.struts` change with the sense of each case.",
        ));
    }
    let seismic = seismic::resolve(execution, Some(cancel))?;
    seismic::apply(&mut execution.model, &seismic);
    divide::check(execution.member_parts())?;
    let members = build_members(execution, execution.member_parts())?;
    let divided = divide::with_joints(&execution.model, &members);
    let model = temperature::model_for_system(&divided, &members, &execution.temperature)?;
    let shells = crate::shells::build(execution)?;
    if members.iter().any(|m| m.variable)
        || shells
            .iter()
            .any(|s| s.loose().is_some() || s.own().is_some())
    {
        return Err(unsupported(
            "matrices: the model has parts whose stiffness changes with their displacements.",
        ));
    }
    let contributions = assemble_elements(&divided, &members, &shells)?;
    let mut system = linear_system(execution, model.as_ref(), &contributions)?;
    cancel.check()?;
    let whole = Whole {
        execution,
        members: &members,
        shells: &shells,
        contributions: &contributions,
        cancel,
    };
    let mut found = match selection.part {
        None => whole.model(&mut system, selection, document)?,
        Some(part) => whole.part(part, &mut system, selection)?,
    };
    let joints: Vec<_> = members
        .iter()
        .flat_map(|m| {
            let places = m.joints.iter().zip(m.element.joints());
            places.map(|(n, at)| json!({"node": n.id.0, "member": m.id.0, "position": at}))
        })
        .collect();
    if !joints.is_empty() {
        found.push(("joints", json!(joints)));
    }
    cancel.check()?;
    Ok(found)
}

struct Whole<'a> {
    execution: &'a input::Execution,
    members: &'a [Member],
    shells: &'a [crate::shells::Built],
    contributions: &'a [ElementContribution],
    cancel: &'a CancelToken,
}

impl Whole<'_> {
    fn cases(&self) -> &[LoadCase] {
        &self.execution.model.cases
    }

    fn model(
        &self,
        system: &mut LinearSystem<Backend>,
        selection: &Selection,
        document: &mut Value,
    ) -> Result<Found, Failure> {
        let free = selection.free;
        let entries = match selection.matrix {
            Kind::Stiffness if free => reduced(system.reduced_stiffness()),
            Kind::Stiffness => Entries::sparse(system.stiffness()),
            Kind::Mass => {
                let kind = self.mass(system, document)?;
                if free {
                    reduced(system.reduced_mass(kind))
                } else {
                    Entries::sparse(system.global_mass(kind))
                }
            }
            Kind::Geometric => {
                let (producers, state) = self.prestress(system)?;
                system.set_geometric_producers(producers)?;
                system.set_geometric_reference(&state.free_displacements)?;
                system.set_link_load(system.global_force(&state.case, state.factor)?)?;
                if free {
                    reduced(&system.reduced_geometric_reference()?)
                } else {
                    Entries::sparse(&system.geometric_at(&state.free_displacements)?)
                }
            }
        };
        let label = |(node, dof): (engine_core::NodeId, engine_core::Dof)| {
            json!([node.0, format!("{dof:?}")])
        };
        let index = |i: usize| {
            let index = u32::try_from(i);
            index.map_err(|_| EngineError::new("ENG-E-0010", "Global index exceeds u32."))
        };
        let dofs = if free {
            let order = system.reduced_stiffness().order();
            (0..order)
                .map(|i| system.try_dof_label(DofIndex(index(i)?)).map(label))
                .collect::<Result<Vec<_>, EngineError>>()?
        } else {
            let map = system.dof_map();
            (0..map.len())
                .map(|i| map.label(DofIndex(index(i)?)).map(label))
                .collect::<Result<Vec<_>, EngineError>>()?
        };
        let mut found = equations(entries, dofs);
        if selection.loads {
            let mut loads = Vec::with_capacity(self.cases().len());
            for case in self.cases() {
                let name = CaseRef(case.name.clone());
                let values = if free {
                    system.settle(&[(name.clone(), 1.0)])?;
                    system.reduced_rhs(&name, 1.0)?
                } else {
                    system.global_force(&name, 1.0)?
                };
                loads.push(load(&case.name, &values));
            }
            system.settle(&[])?;
            found.push(("loads", json!(loads)));
        }
        Ok(found)
    }

    fn part(
        &self,
        part: Part,
        system: &mut LinearSystem<Backend>,
        selection: &Selection,
    ) -> Result<Found, Failure> {
        let missing = |what: &str| -> Failure {
            EngineError::new("ENG-E-0003", format!("selection: missing {what}.")).into()
        };
        let index = match part {
            Part::Member(id) => {
                let at = self.members.iter().position(|m| m.id.0 == id);
                at.ok_or_else(|| missing(&format!("member {id}")))?
            }
            Part::Shell(id) => {
                let at = self.shells.iter().position(|s| s.id().0 == id);
                self.members.len() + at.ok_or_else(|| missing(&format!("shell {id}")))?
            }
            Part::Cell(_) => return Err(unsupported("selection: only solids has cells.")),
        };
        let contribution = &self.contributions[index];
        let produced;
        let matrix = match selection.matrix {
            Kind::Stiffness => &contribution.stiffness,
            Kind::Mass => {
                return Err(unsupported(
                    "selection: the mass of a model is at its nodes, not in its parts.",
                ))
            }
            Kind::Geometric => {
                let (producers, state) = self.prestress(system)?;
                let producer = &producers[index];
                let at = producer.location.iter();
                let u: Vec<_> = at
                    .map(|d| state.global_displacements[d.0 as usize])
                    .collect();
                produced = (producer.eval)(&u)?;
                &produced
            }
        };
        let map = system.dof_map();
        let dofs = contribution.location.iter().map(|&d| {
            let (node, dof) = map.label(d)?;
            Ok(json!([node.0, format!("{dof:?}")]))
        });
        let dofs = dofs.collect::<Result<Vec<_>, EngineError>>()?;
        let mut found = equations(Entries::lower(matrix), dofs);
        let loads = if selection.loads {
            self.part_loads(index, map)?
        } else {
            vec![]
        };
        let named = |values: &dyn Fn(&[f64]) -> Vec<f64>| -> Value {
            let each = self.cases().iter().zip(&loads);
            each.map(|(case, f)| load(&case.name, &values(f))).collect()
        };
        if selection.loads {
            found.push(("loads", named(&|f| f.to_vec())));
        }
        if let Some(local) = self.local(index)? {
            let mut own = json!({
                "axes": local.axes,
                "displacements": local.displacements.entries().json(),
                "entries": Entries::lower(&local.forces.congruent(matrix)?).json(),
                "order": local.forces.rows,
            });
            if selection.loads {
                own["loads"] = named(&|f| local.forces.times(f));
            }
            found.push(("local", own));
        }
        Ok(found)
    }

    /// Nodal forces of what each case puts on a part, temperature included.
    fn part_loads(&self, index: usize, map: &DofMap) -> Result<Vec<Vec<f64>>, Failure> {
        let contribution = &self.contributions[index];
        let mut out = Vec::with_capacity(self.cases().len());
        for (position, case) in self.cases().iter().enumerate() {
            let mut sum = vec![0.0; contribution.location.len()];
            let mut add = |values: &[f64]| {
                for (total, value) in sum.iter_mut().zip(values) {
                    *total += value;
                }
            };
            for load in contribution.loads.iter().filter(|l| l.case.0 == case.name) {
                add(&load.values);
            }
            // A heated bar has its forces at the nodes of the model.
            if let Some(member) = self.members.get(index) {
                if let Some(bar) = temperature::recovery_bar(member, &[(position, 1.0)])? {
                    let coords = member.nodes.iter().map(|n| map.coordinates(*n));
                    let coords = coords.collect::<Result<Vec<_>, _>>()?;
                    let ctx = ElementCtx {
                        dim: member.dim,
                        coords: &coords,
                        params: &member.params,
                    };
                    add(&bar.initial_loads(&ctx)?.unwrap_or_default());
                }
            }
            out.push(sum);
        }
        Ok(out)
    }

    /// The local axes of a part; None for a spring, which already has its own directions.
    fn local(&self, index: usize) -> Result<Option<Local>, Failure> {
        if let Some(at) = index.checked_sub(self.members.len()) {
            let shell = &self.shells[at];
            let axes = shell.with_ctx(|ctx| shell.element().axes(ctx))?;
            let nodes = shell.nodes().len();
            return Ok(Some(Local::new(axes, nodes, Shape::Space, [[0.0; 3]; 2])));
        }
        let (model, member) = (&self.execution.model, &self.members[index]);
        if index >= model.members.len() {
            return Ok(None);
        }
        let bar = member.element.kind().starts_with("truss");
        let axes = if bar {
            let ends = crate::concrete_line::ends(self.execution, index)?;
            along(ends)
        } else {
            crate::concrete_line::axes(self.execution, index)?
        };
        let shape = match (bar, member.dim) {
            (true, dim) => Shape::Bar(dim.dofs().len().min(3) - usize::from(dim == Dim::D2)),
            (false, Dim::D2) => Shape::Plane,
            (false, Dim::D3) => Shape::Space,
        };
        let arms = self.execution.elements[index].offsets;
        Ok(Some(Local::new(axes, member.nodes.len(), shape, arms)))
    }

    /// Gets the masses of the analysis in the system, and says which of its two matrices it uses.
    fn mass(
        &self,
        system: &mut LinearSystem<Backend>,
        document: &mut Value,
    ) -> Result<engine_contracts::MassKind, Failure> {
        let (kind, source) = match self.execution.analyses.first() {
            Some(Analysis::Modal { options: Object(o) }) => (&o.mass_kind, &o.mass_source),
            Some(Analysis::Spectrum { options: Object(o) }) => (&o.mass_kind, &o.mass_source),
            _ => {
                return Err(unsupported(
                    "selection: only modal and responseSpectrum have a mass.",
                ))
            }
        };
        advanced::prepare_mass(
            self.execution,
            self.members,
            self.contributions,
            system,
            source.as_ref().map(|s| &s.0),
            document,
        )?;
        advanced::mass_kind(kind)
    }

    /// What makes the geometric stiffness: its producers, one per part, and the linear state
    /// of the reference case.
    fn prestress(
        &self,
        system: &mut LinearSystem<Backend>,
    ) -> Result<(Vec<GeometricProducer>, engine_analysis::StaticCaseResult), Failure> {
        let reference = match self.execution.analyses.first() {
            Some(Analysis::PDelta { options: Object(o) }) => &o.gravity.0,
            Some(Analysis::Buckling { options: Object(o) }) => &o.reference.0,
            _ => {
                return Err(unsupported(
                    "selection: only pDelta and buckling.linear have a geometric stiffness.",
                ))
            }
        };
        let producers = advanced::geometric_producers(
            self.members,
            self.shells,
            self.contributions,
            system,
            self.execution,
            &[(&reference.case, reference.factor)],
            self.cancel,
        )?;
        let case = (CaseRef(reference.case.clone()), reference.factor);
        let solved = StaticLinear::run_about_with_check(system, &[case], [0.0; 3], &mut || {
            advanced::check_cancel(self.cancel)
        });
        self.cancel.check()?;
        let state = solved?.cases.into_iter().next();
        let state = state.ok_or_else(|| {
            EngineError::new("ENG-E-0012", "matrices: the reference solution is missing.")
        })?;
        Ok((producers, state))
    }
}

fn reduced(m: &engine_linalg::SymMatrix) -> Entries {
    match m.lower() {
        Some(lower) => Entries::sparse(lower),
        None => Entries::lower(m.dense()),
    }
}

/// Right-handed axes with x along a bar, whose other two do not matter.
fn along([a, b]: [[f64; 3]; 2]) -> [[f64; 3]; 3] {
    let (x, _) = unit([0, 1, 2].map(|k| b[k] - a[k]));
    let up = if x[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let (y, _) = unit(cross(up, x));
    [x, y, cross(x, y)]
}

#[derive(Clone, Copy)]
enum Shape {
    /// Only the direction of the bar, out of this many translations of each node.
    Bar(usize),
    /// Ux, Uy, and Rz.
    Plane,
    /// The six components.
    Space,
}

struct Local {
    axes: [[f64; 3]; 3],
    /// Local displacements of the ends from those of the nodes: d = T u.
    displacements: Table,
    /// Local forces at the ends from those at the nodes; with d = T u, k_local = B k Bᵀ.
    forces: Table,
}

impl Local {
    /// `arms` go from each of the first two nodes to the end of the member.
    fn new(axes: [[f64; 3]; 3], nodes: usize, shape: Shape, arms: [[f64; 3]; 2]) -> Self {
        let (rows, cols) = match shape {
            Shape::Bar(dim) => (1, dim),
            Shape::Plane => (3, 3),
            Shape::Space => (6, 6),
        };
        let mut displacements = Table::new(rows * nodes, cols * nodes);
        let mut forces = Table::new(rows * nodes, cols * nodes);
        for node in 0..nodes {
            let arm = arms.get(node).copied().unwrap_or([0.0; 3]);
            for row in 0..rows {
                for col in 0..cols {
                    let (d, f) = match shape {
                        Shape::Bar(_) => (axes[0][col], axes[0][col]),
                        Shape::Plane => {
                            // The rotation of the plane is the last of the six components.
                            let of = |i: usize| if i == 2 { 5 } else { i };
                            block(&axes, arm, of(row), of(col))
                        }
                        Shape::Space => block(&axes, arm, row, col),
                    };
                    displacements.set(node * rows + row, node * cols + col, d);
                    forces.set(node * rows + row, node * cols + col, f);
                }
            }
        }
        Self {
            axes,
            displacements,
            forces,
        }
    }
}

/// Coefficients between the six components of a node and those of an end at `arm` from it, in
/// `axes`. The end moves u + θ × arm, and the moment there is M − arm × F.
fn block(axes: &[[f64; 3]; 3], arm: [f64; 3], row: usize, col: usize) -> (f64, f64) {
    let mut unit = [0.0; 3];
    unit[col % 3] = 1.0;
    let turned = cross(unit, arm);
    let dot = |v: [f64; 3]| crate::concrete_line::dot(axes[row % 3], v);
    match (row < 3, col < 3) {
        (true, true) | (false, false) => (dot(unit), dot(unit)),
        (true, false) => (dot(turned), 0.0),
        // −arm × F = F × arm.
        (false, true) => (0.0, dot(turned)),
    }
}

/// Small dense matrix by rows.
struct Table {
    rows: usize,
    cols: usize,
    values: Vec<f64>,
}

impl Table {
    fn new(rows: usize, cols: usize) -> Self {
        Self {
            rows,
            cols,
            values: vec![0.0; rows * cols],
        }
    }

    fn set(&mut self, row: usize, col: usize, value: f64) {
        self.values[row * self.cols + col] = value;
    }

    fn entries(&self) -> Entries {
        let mut out = Entries::default();
        for (row, values) in self.values.chunks_exact(self.cols).enumerate() {
            for (col, &value) in values.iter().enumerate() {
                out.push(row, col, value);
            }
        }
        out
    }

    fn times(&self, x: &[f64]) -> Vec<f64> {
        let rows = self.values.chunks_exact(self.cols);
        rows.map(|row| row.iter().zip(x).map(|(a, b)| a * b).sum())
            .collect()
    }

    /// B m Bᵀ, of which only the lower triangle is read.
    fn congruent(&self, m: &DMat) -> Result<DMat, EngineError> {
        // Row i of B m, as m is symmetric.
        let half: Vec<Vec<f64>> = self
            .values
            .chunks_exact(self.cols)
            .map(|b| {
                let rows = m.values().chunks_exact(self.cols);
                rows.map(|row| row.iter().zip(b).map(|(a, b)| a * b).sum())
                    .collect()
            })
            .collect();
        let values = half.iter().flat_map(|row| self.times(row)).collect();
        DMat::new(self.rows, self.rows, values)
    }
}

fn solid(
    options: &crate::solids::Options,
    selection: &Selection,
    cancel: &CancelToken,
) -> Result<Found, Failure> {
    if selection.matrix != Kind::Stiffness {
        return Err(unsupported("selection: solids has only its stiffness."));
    }
    let Some((problem, loads)) = solids::equations(options, selection.loads, cancel)? else {
        return Err(unsupported(
            "matrices: solids without `stress` has no stiffness.",
        ));
    };
    let mesh = problem.mesh();
    let dim = mesh.domain().dim();
    let label = |i: usize| {
        let axis = ["Ux", "Uy", "Uz"][i % dim];
        json!([i / dim, axis])
    };
    let place = |cell: usize| -> Vec<usize> {
        let nodes = mesh.cells()[cell].nodes.iter();
        nodes
            .flat_map(|n| (0..dim).map(move |a| n * dim + a))
            .collect()
    };
    match selection.part {
        Some(Part::Cell(cell)) => {
            let element = problem.elements().get(cell).ok_or_else(|| {
                EngineError::new("ENG-E-0003", format!("selection: missing cell {cell}."))
            })?;
            if selection.loads {
                return Err(unsupported(
                    "selection: the loads of solids are of the whole body.",
                ));
            }
            let dofs = place(cell).into_iter().map(label).collect();
            Ok(equations(Entries::lower(&element.stiffness()?), dofs))
        }
        Some(_) => Err(unsupported("selection: solids has cells.")),
        None => {
            let count = mesh.nodes().len() * dim;
            let kept = if selection.free {
                problem.free().to_vec()
            } else {
                (0..count).collect()
            };
            // Row of each displacement in the matrix, if it has one.
            let mut order = vec![None; count];
            for (row, &i) in kept.iter().enumerate() {
                order[i] = Some(row);
            }
            let mut entries = Vec::new();
            for (cell, element) in problem.elements().iter().enumerate() {
                cancel.check()?;
                let (k, place) = (element.stiffness()?, place(cell));
                for (a, values) in place.iter().zip(k.values().chunks_exact(k.cols())) {
                    for (b, &value) in place.iter().zip(values) {
                        if let (Some(row), Some(col)) = (order[*a], order[*b]) {
                            if col <= row {
                                entries.push(engine_linalg::Triplet { row, col, value });
                            }
                        }
                    }
                }
            }
            let whole = SparseMatrix::from_triplets(kept.len(), kept.len(), &entries)?;
            let dofs = kept.iter().map(|&i| label(i)).collect();
            let mut found = equations(Entries::sparse(&whole), dofs);
            if selection.loads {
                let each = loads.iter().map(|(stage, values)| {
                    let values: Vec<_> = kept.iter().map(|&i| values[i]).collect();
                    load(stage, &values)
                });
                found.push(("loads", each.collect()));
            }
            Ok(found)
        }
    }
}
