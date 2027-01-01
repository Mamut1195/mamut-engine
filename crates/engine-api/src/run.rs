//! Execution and serialization, without I/O.
pub(crate) mod advanced;
pub(crate) mod cable_network;
pub(crate) mod composite_beams;
mod concrete_choice;
mod concrete_members;
pub(crate) mod concrete_sections;
mod concrete_trusses;
mod connection_design;
pub(crate) mod connections;
mod divide;
pub(crate) mod footings;
mod foundations;
pub(crate) mod geo;
pub(crate) mod gravity_dams;
pub(crate) mod ground_improvement;
pub(crate) mod liquefaction;
mod load_envelopes;
pub(crate) mod masonry;
mod masonry_design;
mod matrices;
mod modal_pushover;
pub(crate) mod nonlinear;
pub(crate) mod pdelta_combinations;
pub(crate) mod piles;
pub(crate) mod power_lines;
mod prepared;
pub(crate) mod pushover;
pub(crate) mod raft;
pub(crate) mod record_spectrum;
pub(crate) mod retaining_walls;
mod scale;
pub(crate) mod seismic;
mod semi_rigid;
pub(crate) mod sheet_walls;
pub(crate) mod silos;
pub(crate) mod site_response;
pub(crate) mod slopes;
pub(crate) mod soil_structure;
pub(crate) mod soil_tests;
pub(crate) mod solids;
mod spectrum_combinations;
pub(crate) mod staged;
pub(crate) mod static_linear;
mod static_state;
mod steel;
mod steel_design;
pub(crate) mod steel_members;
mod struts;
pub(crate) mod tanks;
mod temperature;
pub(crate) mod vibration;
use crate::analysis_input::Analysis;
use crate::{input, ApiError, CancelToken, Diagnostic, Progress};
use engine_analysis::{
    cuts::Cuts, results::CaseResults, results::MemberRecovery, results::StationResult,
    stories::StoryResult, strips::StripResult, StaticLinear,
};
use engine_assembly::{DofMap, ElementContribution, ElementLoad, LinearSystem};
use engine_contracts::{
    CaseRef, Element, ElementCtx, ElementFactory, ElementParams, JsonValue, ModelView,
};
use engine_core::{Dim, EngineError, EntityRef, Severity};
// The only place where the facade chooses its linear solver.
pub(crate) use engine_linalg::ReferenceBackend as Backend;
pub use matrices::matrices;
pub use prepared::{AnalysisFault, CaseDisplacements, NodeDisplacement, PreparedLinear};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Stable execution status, independent of the host process.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    /// Complete results without warnings.
    Ok,
    /// Complete results with explicit limitations.
    Warning,
    /// Invalid input, including an unknown contract.
    Invalid,
    /// Requested capability is not implemented.
    Unsupported,
    /// Solver did not converge.
    NotConverged,
    /// Singular system or mechanism.
    Unstable,
    /// Cooperative cancellation at a checkpoint.
    Cancelled,
    /// Reserved; this facade does not generate deadlines.
    Timeout,
    /// Internal error reported through a diagnostic.
    InternalError,
}

/// Portable exit code; does not terminate the process.
pub const fn exit_code(status: Status) -> i32 {
    match status {
        Status::Ok => 0,
        Status::Warning => 1,
        Status::Invalid => 2,
        Status::Unsupported => 3,
        Status::NotConverged | Status::Unstable => 4,
        Status::Cancelled => 5,
        Status::Timeout => 6,
        Status::InternalError => 70,
    }
}

/// Boundary outcome, including invalid input or cancellation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// Status also present in the document.
    pub status: Status,
    /// Canonical UTF-8 bytes of `results/1`, without clocks or paths.
    pub document: String,
}
impl Outcome {
    /// Localizes default diagnostic causes without changing the execution status.
    pub fn localized(mut self, lang: crate::Lang) -> Self {
        // Engine-produced documents are valid; retain the original if localization fails.
        if let Ok(document) = crate::localize_document(&self.document, lang) {
            self.document = document;
        }
        self
    }

    /// Exit code for CLI/bindings.
    pub const fn exit_code(&self) -> i32 {
        exit_code(self.status)
    }
}

pub(crate) struct MethodContext<'a> {
    pub execution: &'a input::Execution,
    pub members: &'a [Member],
    pub shells: &'a [crate::shells::Built],
    pub cuts: &'a Cuts,
    pub seismic: &'a seismic::Resolved,
    pub contributions: &'a [ElementContribution],
    pub system: &'a mut LinearSystem<Backend>,
    pub cancel: &'a CancelToken,
    pub progress: &'a mut dyn FnMut(Progress),
    pub document: &'a mut Value,
    pub total: usize,
    pub cases: &'a [CaseResults],
    /// What the design that follows needs of a spectrum, mode by mode.
    pub modal: &'a mut Option<masonry_design::Modal>,
}

pub(crate) struct Failure(pub(crate) Status, pub(crate) Vec<Diagnostic>);
impl Failure {
    /// Adds a datum to its diagnostics, unless they have it already.
    fn with(mut self, name: &str, value: &Value) -> Self {
        for diagnostic in &mut self.1 {
            let data = &mut diagnostic.data;
            data.entry(name).or_insert_with(|| value.clone());
        }
        self
    }
}
impl From<engine_core::Diagnostic> for Failure {
    fn from(d: engine_core::Diagnostic) -> Self {
        Self(Status::Invalid, vec![d.into()])
    }
}
impl From<EngineError> for Failure {
    fn from(e: EngineError) -> Self {
        let status = match e.code {
            "ENG-E-0006" | "ENG-E-0014" => Status::Unstable,
            "ENG-E-0007" => Status::NotConverged,
            "ENG-E-0012" => Status::InternalError,
            "ENG-E-0013" => Status::Unsupported,
            _ => Status::Invalid,
        };
        Self(
            status,
            vec![Diagnostic::from(engine_core::Diagnostic {
                code: e.code,
                severity: Severity::Error,
                entities: e.entities,
                message: e.message,
                hint: None,
            })],
        )
    }
}
impl From<ApiError> for Failure {
    fn from(e: ApiError) -> Self {
        let (status, code) = match &e {
            ApiError::Cancelled => (Status::Cancelled, "API-I-CANCELLED"),
            ApiError::UnknownUnit(_) => (Status::Invalid, "ENG-E-0001"),
            ApiError::UnsupportedSchema(_) => (Status::Invalid, "ENG-E-0009"),
            ApiError::NonFiniteNumber(_) => (Status::Invalid, "ENG-E-0008"),
            _ => (Status::Invalid, "API-E-INPUT"),
        };
        Self(status, vec![diagnostic(code, "error", e.to_string())])
    }
}
fn diagnostic(code: &'static str, severity: &'static str, cause: String) -> Diagnostic {
    Diagnostic {
        code,
        severity,
        entities: vec![],
        cause,
        hint: None,
        data: serde_json::Map::new(),
    }
}

pub(crate) struct Member {
    id: engine_core::MemberId,
    // Both ends and then the joints.
    nodes: Vec<engine_core::NodeId>,
    // Interior nodes of a divided member; the user does not know them.
    joints: Vec<engine_model::Node>,
    variable: bool,
    dim: Dim,
    element: Arc<dyn Element>,
    params: ElementParams,
    // A single source for load_vector and MemberRecovery, without scaled loads.
    loads: Vec<Vec<engine_contracts::MemberLoad>>,
    // Per case. None leaves recovery mechanical. The assembled element stays cold.
    temperature: Vec<Option<temperature::Change>>,
    // Where its forces are read besides the critical places. None are those of any case.
    stations: Option<Vec<f64>>,
}

/// Runs linearStatic, pDelta, pDeltaCombinations, modal, or responseSpectrum with explicit options.
/// Checks cancellation before starting and before/after each callback.
/// Parsing, the validated model, assembly, each case, combinations, and serialization
/// are indivisible. The callback is synchronous and must return normally.
/// A failure discards all partial results; input_sha256 is null if RFC 8785
/// parsing/fingerprinting with mamut-canon did not complete. Iterative methods
/// check between steps/modes.
pub fn run(input_json: &str, cancel: &CancelToken, progress: impl FnMut(Progress)) -> Outcome {
    run_parsed(input_json, cancel, progress).0
}

/// [`run`], and its document as a value, for a caller that would parse the text again.
pub fn run_parsed(
    input_json: &str,
    cancel: &CancelToken,
    mut progress: impl FnMut(Progress),
) -> (Outcome, Value) {
    let mut document = empty_document();
    let result = execute(input_json, cancel, &mut progress, &mut document);
    let status = match result {
        Ok(()) => completed_status(&document),
        Err(Failure(status, diagnostics)) => {
            for key in [
                "nodes",
                "members",
                "cases",
                "combinations",
                "modes",
                "envelopes",
            ] {
                document[key] = json!([]);
            }
            // buckling is an object, not an array. A null would fail results/1.
            if let Some(object) = document.as_object_mut() {
                object.remove("buckling");
                object.remove("shells");
                object.remove("stories");
                object.remove("seismic_loads");
                object.remove("seismic_combinations");
                object.remove("time_history");
                object.remove("harmonic");
                object.remove("random_vibration");
                object.remove("moving_loads");
                object.remove("footfall");
                object.remove("pushover");
                object.remove("load_envelopes");
                object.remove("connection_design");
                object.remove("masonry_design");
                object.remove("concrete_sections");
                object.remove("concrete_members");
                object.remove("concrete_strips");
                object.remove("concrete_walls");
                object.remove("concrete_trusses");
                object.remove("concrete_slabs");
                object.remove("concrete_deflections");
                object.remove("concrete_capacity_shears");
                object.remove("concrete_joints");
                object.remove("concrete_footings");
                object.remove("concrete_straps");
                object.remove("footings");
                object.remove("retaining_walls");
                object.remove("propped_walls");
                object.remove("connections");
                object.remove("cable_networks");
                object.remove("power_lines");
                object.remove("tank_walls");
                object.remove("tank_cells");
                object.remove("tank_flotation");
                object.remove("tank_liquids");
                object.remove("elevated_tanks");
                object.remove("composite_beams");
                object.remove("silos");
                object.remove("gravity_dams");
                object.remove("masonry");
                object.remove("steel_profiles");
                object.remove("steel_members");
                object.remove("slopes");
                object.remove("infinite_slopes");
                object.remove("liquefaction");
                object.remove("sheet_walls");
                object.remove("excavation_bottoms");
                object.remove("excavation_piping");
                object.remove("anchor_lengths");
                object.remove("site_response");
                object.remove("record_spectra");
                object.remove("soil_tests");
                object.remove("stone_columns");
                object.remove("rigid_inclusions");
                object.remove("soil_structure");
                object.remove("piles");
                object.remove("pile_groups");
                object.remove("solids");
                object.remove("staged");
            }
            if !matches!(status, Status::NotConverged | Status::Unstable) {
                document["convergence"] = Value::Null;
            }
            for d in diagnostics {
                push_diagnostic(&mut document, d);
            }
            status
        }
    };
    document["status"] = json!(status);
    // Value contains only serializable types and finite numbers from the domain.
    match crate::json::canonicalize(&mut document) {
        Ok(text) => {
            let outcome = Outcome {
                status,
                document: text,
            };
            (outcome, document)
        }
        Err(_) => {
            let text = internal_document();
            let document = serde_json::from_str(&text).unwrap_or(Value::Null);
            let outcome = Outcome {
                status: Status::InternalError,
                document: text,
            };
            (outcome, document)
        }
    }
}

fn empty_document() -> Value {
    json!({
        "schema": "results/1", "engine_version": env!("CARGO_PKG_VERSION"),
        "git_commit": option_env!("MAMUT_ENGINE_BUILD_COMMIT"),
        "target": env!("MAMUT_ENGINE_TARGET"),
        "contracts": ["engine-input/1", "results/1", "element/1", "system/1"],
        "methods": [], "input_sha256": null, "status": "ok",
        "nodes": [], "members": [], "cases": [], "combinations": [],
        "modes": [], "envelopes": [], "convergence": null, "diagnostics": []
    })
}

fn completed_status(document: &Value) -> Status {
    let warned = document["diagnostics"]
        .as_array()
        .is_some_and(|d| d.iter().any(|d| d["severity"] == "warning"));
    if warned {
        Status::Warning
    } else {
        Status::Ok
    }
}

/// Document of a run that completes; otherwise its failure, before serialization.
pub(crate) fn complete(input_json: &str) -> Result<String, AnalysisFault> {
    let mut document = empty_document();
    execute(input_json, &CancelToken::new(), &mut |_| {}, &mut document)?;
    document["status"] = json!(completed_status(&document));
    Ok(crate::json::canonical_value(document)?)
}

fn internal_document() -> String {
    // Constant envelope valid even if output serialization were to fail.
    format!(concat!("{{\"cases\":[],\"combinations\":[],\"contracts\":[\"engine-input/1\",\"results/1\"],",
        "\"convergence\":null,\"diagnostics\":[{{\"cause\":\"Error al serializar results/1\",\"code\":\"ENG-E-0012\",",
        "\"entities\":[],\"hint\":null,\"severity\":\"error\"}}],\"engine_version\":\"{}\",\"envelopes\":[],",
        "\"git_commit\":{},\"input_sha256\":null,\"members\":[],\"methods\":[],\"modes\":[],\"nodes\":[],\"schema\":\"results/1\",\"status\":\"internalError\",\"target\":\"{}\"}}"),
        env!("CARGO_PKG_VERSION"),
        option_env!("MAMUT_ENGINE_BUILD_COMMIT").map_or_else(|| "null".into(), |s| format!("\"{s}\"")),
        env!("MAMUT_ENGINE_TARGET"))
}

fn step(
    cancel: &CancelToken,
    progress: &mut dyn FnMut(Progress),
    stage: &'static str,
    completed: usize,
    total: usize,
) -> Result<(), Failure> {
    cancel.check()?;
    progress(Progress {
        operation: "run",
        stage,
        completed,
        total,
    });
    cancel.check()?;
    Ok(())
}

fn execute(
    input_json: &str,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(Progress),
    document: &mut Value,
) -> Result<(), Failure> {
    cancel.check()?;
    let value = crate::json::parse(input_json)?;
    document["input_sha256"] = json!(crate::fingerprint_value(&value)?);
    let schema = value
        .get("schema")
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::InvalidInput("schema is required".into()))?;
    if schema != "engine-input/1" {
        return Err(ApiError::UnsupportedSchema(schema.into()).into());
    }
    // The analysis starts from the input again while the stiffness of its joints changes.
    let source = semi_rigid::wanted(&value).then(|| value.clone());
    let mut execution = input::decode(value)?;
    if let Some(found) = advanced::single_analysis_diagnostic(&execution) {
        return Err(Failure(Status::Invalid, vec![found]));
    }
    let method = crate::methods::resolve(
        execution.methods[0],
        crate::methods::INPUT_CONTRACT,
        execution.allow_experimental,
    )?;
    let total = (method.budget)(&execution);
    step(cancel, progress, "parse", 1, total)?;
    document["methods"] = json!(execution.methods);
    document["diagnostics"] = json!(accepted(&execution)?);
    step(cancel, progress, "model", 2, total)?;
    if let crate::methods::Runner::Standalone(execute) = method.execute {
        execute(&execution, cancel, progress, document, total)?;
        return step(cancel, progress, "serialization", total, total);
    }
    let settled = semi_rigid::settle(source, &mut execution, cancel, &mut |trial, document| {
        solve_model(trial, &method, cancel, &mut |_| {}, document, total).map(|_| ())
    })?;
    let modal = solve_model(&mut execution, &method, cancel, progress, document, total)?;
    if let Some(options) = &execution.foundations {
        foundations::execute(&execution, options, cancel, document)?;
    }
    if let Some(options) = &execution.concrete_design {
        concrete_members::execute(&execution, options, cancel, document)?;
    }
    if let Some(options) = &execution.steel_design {
        steel_design::execute(&execution, options, cancel, document)?;
    }
    if let Some(options) = &execution.connection_design {
        connection_design::execute(&execution, options, &settled, cancel, document)?;
    }
    if let Some(options) = &execution.masonry_design {
        masonry_design::execute(&execution, options, modal.as_ref(), cancel, document)?;
    }
    if !execution.load_envelopes.is_empty() {
        load_envelopes::execute(&execution, cancel, document)?;
    }
    for warning in crate::shell_beds::tension(&execution, document) {
        push_warning(document, "API-W-GROUND-TENSION", warning);
    }
    for warning in crate::member_beds::tension(&execution, document) {
        push_warning(document, "API-W-GROUND-TENSION", warning);
    }
    if let Some(warning) = scale::displacements(&execution, document) {
        push_diagnostic(document, warning);
    }
    step(cancel, progress, "serialization", total, total)
}

/// The warnings of [`validation`], or its failure if it found errors.
fn accepted(execution: &input::Execution) -> Result<Vec<Diagnostic>, Failure> {
    let diagnostics = validation(execution);
    if !diagnostics.iter().any(|d| d.severity == "error") {
        return Ok(diagnostics);
    }
    let status = if diagnostics.iter().any(|d| d.code == "ENG-E-0013") {
        Status::Unsupported
    } else {
        Status::Invalid
    };
    Err(Failure(status, diagnostics))
}

/// Solves the model, and adds its results without the designs that read them.
fn solve_model(
    execution: &mut input::Execution,
    method: &crate::methods::EngineMethod,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(Progress),
    document: &mut Value,
    total: usize,
) -> Result<Option<masonry_design::Modal>, Failure> {
    let seismic = seismic::resolve(execution, Some(cancel))?;
    if !seismic.is_empty() {
        document["seismic_loads"] = seismic::results(execution, &seismic);
        seismic::apply(&mut execution.model, &seismic);
    }
    divide::check(execution.member_parts())?;
    let paired = !execution.struts.is_empty();
    if paired {
        struts::add_cases(execution);
    }
    let mut members = build_members(execution, execution.member_parts())?;
    if paired {
        struts::settle(execution, &mut members, cancel)?;
    }
    let model = &execution.model;
    let divided = divide::with_joints(model, &members);
    let model_for_system =
        temperature::model_for_system(&divided, &members, &execution.temperature)?;
    let shells = crate::shells::build(execution)?;
    let mut beds = crate::shell_beds::readings(execution, &shells)?;
    beds.extend(crate::member_beds::readings(execution, &|id| {
        let member = members.iter().find(|m| m.id.0 == id);
        let joints = member.into_iter().flat_map(|m| &m.joints);
        joints.map(|n| (n.id, n.coordinates)).collect()
    })?);
    let cuts = Cuts {
        stories: crate::stories::build(execution)?,
        strips: crate::strips::build(execution)?,
        beds,
        links: crate::stories::links(execution),
        edges: crate::shells::edge_moments(execution, &shells)?,
    };
    let contributions = assemble_elements(&divided, &members, &shells)?;
    let mut system = linear_system(execution, model_for_system.as_ref(), &contributions)?;
    if !execution.diaphragms.is_empty() {
        push_warning(document, "API-W-DIAPHRAGM-RECOVERY", "#84: recuperación con diafragmas sin cobertura de pruebas del dominio; revisar equilibrio y resultados.".into());
    }
    step(cancel, progress, "assembly", 3, total)?;
    identities(document, execution, &members);
    if !shells.is_empty() {
        document["shells"] = crate::shells::identities(&execution.shells, &shells)?;
    }
    let mut modal = None;
    let solved = method.run(MethodContext {
        execution,
        members: &members,
        shells: &shells,
        cuts: &cuts,
        seismic: &seismic,
        contributions: &contributions,
        system: &mut system,
        cancel,
        progress,
        document,
        total,
        cases: &[],
        modal: &mut modal,
    });
    solved.map_err(|failure| divide::name_joints(failure, &members))?;
    if !cuts.stories.is_empty() {
        // After the method, which may take the mass from loads.
        let found = crate::stories::identities(&cuts.stories, &mut system, &mut || {
            advanced::check_cancel(cancel)
        });
        cancel.check()?;
        document["stories"] = found?;
        if let Some(modal) = &mut modal {
            modal.document["stories"] = document["stories"].clone();
        }
    }
    if paired {
        struts::write(execution, document);
    }
    Ok(modal)
}

/// The system of `model`, with the constraints of the input and what each case moves.
fn linear_system(
    e: &input::Execution,
    model: &engine_model::Model,
    contributions: &[ElementContribution],
) -> Result<LinearSystem<Backend>, EngineError> {
    let mut system = LinearSystem::from_model_with_links(
        Backend,
        model,
        contributions,
        &e.prescribed,
        &e.diaphragms,
        &e.rigid_links,
    )?;
    for (case, moves) in e.model.cases.iter().zip(&e.settlements) {
        if !moves.is_empty() {
            system.set_settlements(&CaseRef(case.name.clone()), moves)?;
        }
    }
    Ok(system)
}

fn identities(document: &mut Value, execution: &input::Execution, members: &[Member]) {
    let model = &execution.model;
    // Identities/geometry above; numerical responses always within their case.
    document["nodes"] = json!(model.nodes.iter().map(|n| json!({"id": n.id.0, "dim": format!("{:?}", n.dim), "coordinates": n.coordinates, "dofs": n.dofs.iter().map(|d| format!("{d:?}")).collect::<Vec<_>>()})).collect::<Vec<_>>());
    let mut identities: Vec<_> = model.members.iter().zip(members).map(|(m, built)| json!({"id": m.id.0, "nodes": m.nodes.map(|n| n.0), "section": m.section, "law": if crate::fibers::is(built.element.kind()) { "" } else { m.law.as_str() }, "element": built.element.kind()})).collect();
    let laws = execution
        .springs
        .iter()
        .map(|s| s.law.as_deref().unwrap_or(""));
    let laws = laws.chain(execution.isolators.iter().map(|_| ""));
    identities.extend(members.iter().skip(model.members.len()).zip(laws).map(|(m, law)| {
        let ends: &[&str] = if m.nodes.len() == 1 { &["j"] } else { &["i", "j"] };
        let labels: Vec<_> = ends.iter().flat_map(|end| m.element.dofs_per_node().iter().map(move |dof| format!("{end}.{dof:?}"))).collect();
        json!({"id": m.id.0, "nodes": m.nodes.iter().map(|n| n.0).collect::<Vec<_>>(), "section": "", "law": law, "element": m.element.kind(), "end_dofs": labels})
    }));
    document["members"] = json!(identities);
}

fn push_warning(document: &mut Value, code: &'static str, cause: String) {
    push_diagnostic(document, diagnostic(code, "warning", cause));
}
fn push_diagnostic(document: &mut Value, diagnostic: Diagnostic) {
    if let Some(d) = document["diagnostics"].as_array_mut() {
        d.push(json!(diagnostic));
    }
}

type ElementBuilder = fn() -> Box<dyn ElementFactory>;
// Single registry: adding an element here makes it runnable and publishes it in capabilities().
const MEMBER_ELEMENTS: &[(&str, ElementBuilder)] = &[
    ("frame2d.euler_elastic", || {
        Box::new(engine_elements_frame::FrameFactory)
    }),
    ("frame3d.euler_elastic", || {
        Box::new(engine_elements_frame3d::FrameFactory)
    }),
    ("truss2d.linear", || {
        Box::new(engine_elements_truss::TrussFactory::new(Dim::D2))
    }),
    ("truss3d.linear", || {
        Box::new(engine_elements_truss::TrussFactory::new(Dim::D3))
    }),
    ("frame2d.winkler", || {
        Box::new(engine_elements_frame::WinklerFactory)
    }),
    ("frame3d.winkler", || {
        Box::new(engine_elements_frame3d::WinklerFactory)
    }),
];

pub(crate) fn element_kinds() -> Vec<&'static str> {
    MEMBER_ELEMENTS
        .iter()
        .map(|(kind, _)| *kind)
        .chain([crate::fibers::PLANE, crate::fibers::SPACE])
        .chain(crate::extensions::SPRING_KINDS)
        .chain([crate::isolators::KIND])
        .chain(crate::shells::KINDS)
        .collect()
}

/// Members and springs of the model, with every frame member in `parts` equal parts.
fn build_members(execution: &input::Execution, parts: usize) -> Result<Vec<Member>, Failure> {
    let model = &execution.model;
    let mut divider = divide::Divider::new(model, parts);
    // linearStatic reads the places of its envelopes apart.
    let linear = matches!(execution.analyses.first(), Some(Analysis::LinearStatic {}));
    let shared = crate::load_envelopes::places(execution).filter(|_| !linear);
    let with_defaults = |mut places: Vec<f64>| {
        places.extend(engine_analysis::results::DEFAULT_STATIONS);
        places.sort_by(f64::total_cmp);
        places.dedup();
        places
    };
    let stations = shared.clone().map(with_defaults);
    let mut compared = crate::concrete_members::places(execution);
    if shared.is_some() {
        for (id, sides) in crate::load_envelopes::jumps(execution) {
            compared.entry(id.0).or_default().extend(sides);
        }
    }
    let map = DofMap::new(&model.nodes)?;
    let second_order = execution
        .analyses
        .first()
        .is_some_and(Analysis::second_order);
    let dimensions: BTreeMap<_, _> = model.nodes.iter().map(|n| (n.id, n.dim)).collect();
    // Loads of each member by case, in input order.
    let mut span_loads: Vec<BTreeMap<engine_core::MemberId, Vec<engine_contracts::MemberLoad>>> =
        vec![BTreeMap::new(); execution.loads.len()];
    for (by_member, loads) in span_loads.iter_mut().zip(&execution.loads) {
        for (id, load) in loads {
            by_member.entry(*id).or_default().push(load.clone());
        }
    }
    let hinges = crate::hinges::Hinges::build(execution)?;
    let loose = crate::member_beds::loose(execution)?;
    let mut members = Vec::new();
    for (index, (m, beam)) in model.members.iter().zip(&execution.elements).enumerate() {
        let kind = &beam.kind;
        let orientation = &beam.orientation;
        let mut build = || -> Result<Member, EngineError> {
            let dimension = |id| {
                dimensions
                    .get(&id)
                    .copied()
                    .ok_or_else(|| EngineError::new("ENG-E-0003", "Missing node"))
            };
            let dim = dimension(m.nodes[0])?;
            if dimension(m.nodes[1])? != dim {
                return Err(EngineError::new("ENG-E-0010", "End dimensions differ"));
            }
            let kind = if kind.is_empty() {
                match dim {
                    Dim::D2 => "frame2d.euler_elastic",
                    Dim::D3 => "frame3d.euler_elastic",
                }
            } else {
                kind.as_str()
            };
            let section = model
                .sections
                .iter()
                .find(|s| s.id == m.section)
                .ok_or_else(|| EngineError::new("ENG-E-0003", "Missing section"))?;
            let law = model
                .laws
                .iter()
                .find(|l| l.name == m.law)
                .ok_or_else(|| EngineError::new("ENG-E-0003", "Missing law"))?;
            let mut fields = BTreeMap::new();
            let mut params = ElementParams::default();
            for p in section.properties.iter().chain(&law.parameters) {
                if fields
                    .insert(p.name.clone(), JsonValue::Number(p.value))
                    .is_some()
                {
                    return Err(EngineError::new(
                        "ENG-E-0002",
                        format!("Duplicate parameter {}", p.name),
                    ));
                }
                params.scalars.insert(p.name.clone(), p.value);
            }
            if let Some(o) = orientation {
                fields.insert(
                    "orientation".into(),
                    JsonValue::Array(o.iter().map(|v| JsonValue::Number(*v)).collect()),
                );
            }
            for (key, release) in [
                ("release_i", &beam.release_i),
                ("release_j", &beam.release_j),
            ] {
                if let Some(release) = release {
                    let value = match release {
                        crate::extensions::Release::Plane(v) => JsonValue::Bool(*v),
                        crate::extensions::Release::Spatial(v) => {
                            JsonValue::Array(v.iter().map(|b| JsonValue::Bool(*b)).collect())
                        }
                    };
                    fields.insert(key.into(), value);
                }
            }
            if let Some(w) = &beam.winkler {
                for (key, value) in [("k", w.k), ("ky", w.ky), ("kz", w.kz)] {
                    if let Some(value) = value {
                        if fields
                            .insert(key.into(), JsonValue::Number(value))
                            .is_some()
                        {
                            return Err(crate::extensions::invalid("Duplicate Winkler property."));
                        }
                    }
                }
            }
            let coords = m
                .nodes
                .iter()
                .map(|n| map.coordinates(*n))
                .collect::<Result<Vec<_>, _>>()?;
            let nodes = m
                .nodes
                .iter()
                .copied()
                .zip(coords.iter().copied())
                .collect::<Vec<_>>();
            let untwisted = [&beam.release_i, &beam.release_j].iter().all(|release| {
                matches!(
                    release,
                    Some(crate::extensions::Release::Spatial([true, ..]))
                )
            });
            let ends = [0, 1].map(|end| {
                let (node, arm) = (nodes[end].1, beam.offsets[end]);
                [0, 1, 2].map(|axis| node[axis] + arm[axis])
            });
            let [dx, dy, dz] = [0, 1, 2].map(|axis| ends[1][axis] - ends[0][axis]);
            let length = if dim == Dim::D2 {
                engine_core::math::hypot(dx, dy)
            } else {
                engine_core::math::sqrt(dx * dx + dy * dy + dz * dz)
            };
            let hinged = beam.hinges != [None, None];
            let pushing = loose.get(&m.id.0).copied();
            let variable = crate::fibers::is(kind)
                || pushing.is_some()
                || (kind == "frame3d.euler_elastic" && (second_order || hinged));
            // One part of the member; only the first and the last one reach its ends.
            let make = |first: bool, last: bool| -> Result<Box<dyn Element>, EngineError> {
                let mut fields = fields.clone();
                let mut offsets = beam.offsets;
                let mut springs = beam.springs.map(crate::extensions::EndSprings::all);
                for (reached, release, arm) in [(first, "release_i", 0), (last, "release_j", 1)] {
                    if !reached {
                        fields.remove(release);
                        offsets[arm] = [0.0; 3];
                        springs[arm] = [None; 3];
                    }
                }
                // The first part already leaves the member without torsion: with the last one
                // released too, the joints between them would spin freely.
                if untwisted && last && !first {
                    if let Some(JsonValue::Array(released)) = fields.get_mut("release_j") {
                        released[0] = JsonValue::Bool(false);
                    }
                }
                let element: Box<dyn Element> = match execution.fibers.get(&m.section) {
                    Some(_) if (kind == crate::fibers::PLANE) != (dim == Dim::D2) => {
                        return Err(EngineError::new(
                            "ENG-E-0010",
                            "frame2d.fiber requires D2 nodes, and frame3d.fiber, D3 nodes.",
                        ))
                    }
                    Some(fibers) if dim == Dim::D2 => {
                        Box::new(fibers.plane(&execution.laws, second_order, length)?)
                    }
                    Some(fibers) => {
                        let orientation = orientation.ok_or_else(|| {
                            EngineError::new("ENG-E-0010", "frame3d.fiber requires orientation.")
                        })?;
                        let bar =
                            fibers.space(&execution.laws, orientation, second_order, length)?;
                        Box::new(bar.with_hinges(hinges.of(&beam.hinges)?)?)
                    }
                    None if pushing.is_some() => {
                        let view = ModelView { dim, nodes: &nodes };
                        crate::member_beds::pushing(fields, &view, pushing)?
                    }
                    None if variable => {
                        let view = ModelView { dim, nodes: &nodes };
                        let elastic = engine_elements_frame3d::build_frame(
                            &JsonValue::Object(fields),
                            &view,
                        )?;
                        let bar = engine_elements_frame3d::PlasticFrame3D::elastic(
                            &elastic,
                            second_order,
                            length,
                        )?;
                        let bar = bar.with_hinges(hinges.of(&beam.hinges)?)?;
                        match vibration::elastic_damping(execution, m.id.0)
                            .filter(|t| hinged && *t > 0.0)
                        {
                            Some(time) => Box::new(bar.with_damping(time)?),
                            None => Box::new(bar),
                        }
                    }
                    None if kind == "frame3d.euler_elastic" => {
                        engine_elements_frame3d::build_member(
                            &JsonValue::Object(fields),
                            &ModelView { dim, nodes: &nodes },
                            !(first && last),
                        )?
                    }
                    None => {
                        let factory = MEMBER_ELEMENTS
                            .iter()
                            .find(|(name, _)| *name == kind)
                            .map(|(_, factory)| factory())
                            .ok_or_else(|| {
                                EngineError::new(
                                    "ENG-E-0013",
                                    format!("Unsupported element {kind}"),
                                )
                            })?;
                        factory.build(
                            &JsonValue::Object(fields),
                            &ModelView { dim, nodes: &nodes },
                        )?
                    }
                };
                let element = if springs.iter().flatten().all(Option::is_none) {
                    element
                } else {
                    let axes = crate::concrete_line::axes(execution, index)?;
                    Box::new(engine_elements_frame::ElasticEnds::new(
                        element, axes, springs,
                    )?)
                };
                Ok(if offsets == [[0.0; 3]; 2] {
                    element
                } else {
                    Box::new(engine_elements_frame::RigidOffsets::new(element, offsets)?)
                })
            };
            let (element, joints) = divider.build(kind, (dim, &coords), make)?;
            let mut loads: Vec<Vec<_>> = span_loads
                .iter()
                .map(|loads| loads.get(&m.id).cloned().unwrap_or_default())
                .collect();
            if let Some([y, z]) = beam.load_point {
                let [_, along_y, along_z] = crate::concrete_line::axes(execution, index)?;
                let arm = [0, 1, 2].map(|k| y * along_y[k] + z * along_z[k]);
                for load in loads.iter_mut().flatten() {
                    *load = load.clone().beside(arm)?;
                }
            }
            for (loads, acceleration) in loads.iter_mut().zip(&execution.self_weight) {
                if let Some(acceleration) = *acceleration {
                    loads.push(element.self_weight(acceleration)?);
                }
            }
            let temperature = temperature::for_member(
                m.id,
                dim,
                element.kind(),
                &execution.temperature,
                &mut loads,
            )?;
            Ok(Member {
                id: m.id,
                nodes: m
                    .nodes
                    .into_iter()
                    .chain(joints.iter().map(|n| n.id))
                    .collect(),
                joints,
                variable,
                dim,
                element: Arc::from(element),
                params,
                loads,
                temperature,
                stations: match compared.remove(&m.id.0) {
                    Some(mut own) => {
                        own.extend(shared.iter().flatten());
                        Some(with_defaults(own))
                    }
                    None => stations.clone(),
                },
            })
        };
        members.push(build().map_err(|mut e| {
            e.entities.push(EntityRef::Member(m.id));
            e
        })?);
    }
    for spring in &execution.springs {
        let (dim, element) = spring.build(execution)?;
        members.push(Member {
            id: engine_core::MemberId(spring.id),
            nodes: spring
                .nodes
                .iter()
                .map(|&n| engine_core::NodeId(n))
                .collect(),
            joints: vec![],
            variable: spring.kind == "spring.nonlinear",
            dim,
            element: Arc::from(element),
            params: ElementParams::default(),
            loads: vec![vec![]; model.cases.len()],
            temperature: vec![None; model.cases.len()],
            stations: stations.clone(),
        });
    }
    for isolator in &execution.isolators {
        members.push(Member {
            id: engine_core::MemberId(isolator.id),
            nodes: isolator
                .nodes
                .iter()
                .map(|&n| engine_core::NodeId(n))
                .collect(),
            joints: vec![],
            variable: true,
            dim: Dim::D3,
            element: Arc::from(isolator.build(execution)?),
            params: ElementParams::default(),
            loads: vec![vec![]; model.cases.len()],
            temperature: vec![None; model.cases.len()],
            stations: stations.clone(),
        });
    }
    Ok(members)
}

fn assemble_elements(
    model: &engine_model::Model,
    members: &[Member],
    shells: &[crate::shells::Built],
) -> Result<Vec<ElementContribution>, Failure> {
    let mut contributions = assemble_members(model, members)?;
    let map = DofMap::new(&model.nodes)?;
    contributions.extend(crate::shells::contributions(shells, &map, &model.cases)?);
    Ok(contributions)
}

/// Whether a member has a contribution to the system. The loads of a variable one are constant,
/// although its stiffness is not there.
fn assembled(m: &Member) -> bool {
    !m.variable || m.loads.iter().any(|case| !case.is_empty())
}

fn assemble_members(
    model: &engine_model::Model,
    members: &[Member],
) -> Result<Vec<ElementContribution>, Failure> {
    let map = DofMap::new(&model.nodes)?;
    members
        .iter()
        .filter(|m| assembled(m))
        .map(|m| {
            let assemble = || -> Result<ElementContribution, EngineError> {
                let coords = m
                    .nodes
                    .iter()
                    .map(|n| map.coordinates(*n))
                    .collect::<Result<Vec<_>, _>>()?;
                let ctx = ElementCtx {
                    dim: m.dim,
                    coords: &coords,
                    params: &m.params,
                };
                let mut location = Vec::new();
                for &node in &m.nodes {
                    for &dof in m.element.dofs_per_node() {
                        location.push(map.global_index(node, dof)?);
                    }
                }
                let mut loads = Vec::new();
                for (case, member_loads) in model.cases.iter().zip(&m.loads) {
                    for load in member_loads {
                        loads.push(ElementLoad {
                            case: CaseRef(case.name.clone()),
                            values: m.element.load_vector(&ctx, load)?,
                        });
                    }
                }
                Ok(ElementContribution {
                    stiffness: if m.variable {
                        engine_linalg::DMat::zeros(location.len(), location.len())?
                    } else {
                        m.element
                            .respond(&ctx, &vec![0.0; location.len()], &[])?
                            .tangent
                    },
                    location,
                    mass_lumped: None,
                    mass_consistent: None,
                    geometric: None,
                    loads,
                })
            };
            assemble().map_err(|mut e| {
                e.entities.push(EntityRef::Member(m.id));
                Failure::from(e)
            })
        })
        .collect()
}

/// Moves each part into its parent: nesting `json!` would copy the whole tree per level.
fn with_arrays<const N: usize>(mut object: Value, arrays: [(&str, Vec<Value>); N]) -> Value {
    for (key, values) in arrays {
        object[key] = Value::Array(values);
    }
    object
}

fn case_json(case: &CaseResults) -> Value {
    let nodes = case.nodes.iter().map(|n| json!({"id": n.id.0, "displacements": n.displacements, "prescribed_displacements": n.prescribed_displacements, "reactions": n.reactions}));
    let members = case.members.iter().map(|m| {
        let extremes = m.extremes.iter().map(|e| json!({"field": format!("{:?}", e.field), "max": {"value": e.max.value, "at_station": e.max.at_station}, "min": {"value": e.min.value, "at_station": e.min.at_station}}));
        with_arrays(
            json!({"id": m.id.0, "end_forces_local": m.end_forces_local}),
            [("stations", stations_json(&m.stations)), ("extremes", extremes.collect())],
        )
    });
    let mut object = with_arrays(
        json!({"case": case.case.0, "factor": case.factor}),
        [("nodes", nodes.collect()), ("members", members.collect())],
    );
    if !case.surfaces.is_empty() {
        object["shells"] = crate::shells::results(&case.surfaces);
    }
    crate::shell_beds::add_results(&mut object, &case.beds);
    crate::member_beds::add(&mut object, &case.beds);
    add_cuts(&mut object, &case.stories, &case.strips);
    object
}

fn stations_json(stations: &[StationResult]) -> Vec<Value> {
    let stations = stations.iter();
    stations
        .map(|s| json!({"position": s.position, "forces_local": s.forces_local}))
        .collect()
}

/// Adds the stories and strips to a case, if the model has them.
fn add_cuts(object: &mut Value, stories: &[StoryResult], strips: &[StripResult]) {
    if !stories.is_empty() {
        object["stories"] = crate::stories::results(stories);
    }
    if !strips.is_empty() {
        let strips = strips.iter().map(|s| {
            with_arrays(
                json!({"id": s.id}),
                [("stations", stations_json(&s.stations))],
            )
        });
        object["strips"] = strips.collect();
    }
}

// Historical English reference used only to verify catalog compatibility.
#[cfg(test)]
pub(crate) fn explain(code: &str) -> Option<&'static str> {
    match code {
        "API-E-SFC-OPTIONS" => Some("SFC-010: nonlinearStatic, soilProfile, and consolidation1d are Experimental pending ENG-VAL-006 coverage (Jonathan's decision via J0 2026-10-20); they require options.allow_experimental = true at the job root. Check compatibility between method, spring, law, Winkler, and releases. Physical parameters and soil provenance are explicit; see docs/METHODS_GUIDE.md."),
        "API-E-CONSOLIDATION-WORK" => Some("consolidation1d exceeds MAX_CONSOLIDATION_WORK = 50000000: the sum of substeps across the entire history, split at load breakpoints and output times, multiplied by the total element count. Reduce the history/mesh or increase max_step_s. Rejected during validation, before integration; see docs/METHODS_GUIDE.md."),
        "API-E-CONSOLIDATION-COST" => Some("consolidation1d exceeds MAX_CONSOLIDATION_COST = 500000000 (Σ intervals n³ + Σ substeps n², n free nodes: elements for single drainage, elements−1 for double drainage), MAX_CONSOLIDATION_SEGMENTS = 256, or MAX_CONSOLIDATION_SUBSTEPS = 100000. Intervals join load breakpoints and output times across the entire history, including after the last output; each contributes max(1, ceil(interval/max_step_s)) substeps. Saturating u128 arithmetic, without deducting reused factors. Rejected during validation with invalid / exit 2; reduce the history/mesh/outputs or increase max_step_s. Budget calibrated in release mode with a target of ≤5 s, without a deadline guarantee on other machines; see docs/METHODS_GUIDE.md and provenance/ENG-SFC-010.md, r3."),
        "API-E-INPUT" => Some("Invalid JSON or engine-input/1 structure. Check fields, types, and member load references. nonlinearStatic, soilProfile, and consolidation1d are Experimental pending ENG-VAL-006: they require options.allow_experimental = true at the job root."),
        "API-I-CANCELLED" => Some("Cooperative cancellation requested between stages, before combine/factorize for each consolidation interval, between blocks of up to 16 columns in its reference factorization, or before each substep. Partial responses are not emitted."),
        "API-W-CONNECTION-STIFFNESS" => Some("The stiffness of a semi_rigid end of connection_design is not that of its joint under these forces, because the search ended before, or the joint turns more than it can. change says how far the last two values were, relative to the stiffness. Give more max_iterations, or a stronger joint: near its strength, a joint only turns as much as the rest of the structure lets it."),
        "API-W-COMBINED-PRESCRIBED" => Some("Follow-up #85: prescribed displacements in a combination are the sum of factor·δ, including a single weighted settlement. Check the explicit factor; multiple nonzero settlement cases are rejected."),
        "API-W-DIAPHRAGM-RECOVERY" => Some("Follow-up #84: recovery with diaphragms lacks domain test coverage. Check equilibrium and results before using them."),
        "API-W-HISTORY-STOPPED" => Some("The response in time of a nonlinear structure ends before its last instant because a step found no equilibrium, even divided 1024 times, or because something turns more than rotation_limit; the message says which. The results up to there are valid. It is usually the collapse of the structure. If no equilibrium was found and it is not a collapse, give more substeps or max_iterations, or hardening to what yields."),
        "API-W-INPUT-SCALE" => Some("A material or a section has a value that no structure has, almost always because of its units: E below 1e9 Pa, rho above 22600 kg/m³, an inertia too large for the size of the model, or, with self_weight, no density or a gravity that is not an acceleration. With pressure_loads, also a unit weight below 1000 N/m³, lighter than any liquid. The input is SI: N, m, Pa, and kg. The results are those of the values received."),
        "API-W-LARGE-DISPLACEMENT" => Some("A node moves more than the size of the whole model, so a linear analysis does not describe it. Check the units of E, inertias, and loads, which are Pa, m⁴, and N, and then the supports."),
        "API-W-LARGE-ROTATION" => Some("stagedConstruction supposes small rotations: the axes of members and shells do not turn, and what a bent member loses of its length is not counted. Against the exact solution of a cantilever in compression, the sideways displacements have an error of 1 % when something turns 0.1 rad, and of 5 % with 0.23 rad, up to 80 % of the critical load. Closer to it the error comes sooner: at 95 %, with 0.06 and 0.14 rad. The warning looks at the rotations of the nodes and of the line between the ends of each member and spring, from 0.1 rad on. It is usually a structure that is too flexible or about to buckle, or a unit mistake: brace it or stiffen it."),
        "API-W-LATERAL-PARTS" => Some("With second_order, stagedConstruction finds when a member turns over sideways between its nodes from the parts that member_parts gives it. The load comes out too high, on the unsafe side: against the exact bar with warping, by up to 3 % with 2 parts and 0.5 % with 4 in profiles with two axes of symmetry, but by up to 13 % and 2 % in those with one, such as tees, angles, and unequal flanges. One part does not see it at all. The warning is for sections with Iw, ys, zs, beta_y, beta_z, or a profile: with one axis of symmetry and fewer than 8 parts, and with any of them and one part. Give member_parts 8, or 4 if 2 % is enough. If other nodes already divide the length that can turn over, the error is that of all its parts together."),
        "API-W-LONG-TERM-BUCKLING" => Some("With second_order, stagedConstruction compares the axial forces of the stages that last with the critical ones of the stiffness left when creep ends: that of a load of that moment, with its whole creep coefficient. Over them, but under the critical ones of that instant, each time has an equilibrium, so there is no error, and the deflections are those of that time. If the material does not age they grow without end. If it ages they may stop: a little over that load, at several times the first ones, and at 1.5 times that load, at tens of times. Brace or stiffen the structure, or load it less or later. A creep table counts up to its longest duration. The stages before the last one that adds or removes parts or supports are not compared, because they do not last."),
        "API-W-MASS-PROJECTION" => Some("#86: load-to-mass conversion rejects any negative projection, without tolerance; gravity not aligned with the axes may cause rejection due to rounding."),
        "API-W-MODES-ADDED" => Some("The last mode requested has others with the same frequency, as in a symmetric plan, where modes come in pairs. One of them alone has only part of their mass and depends on arbitrary axes, so the engine adds the rest of the group. Tables or damping given per mode use the last one for the added modes. Request that number of modes to avoid the warning."),
        "API-W-PUNCHING" => Some("The shear around a column exceeds the resistance given in punching of concrete_design at some point of pushover, nonlinearStatic, or timeHistory with nonlinear. The message has the first one: column, perimeter, displacement of the control, load factor or time, and utilization. path in concrete_slabs has it for every perimeter. The analysis does not take the connection away, so its results from that point on are not valid. Give the slab more depth, a larger column, or shear reinforcement, or end the analysis before."),
        "API-W-PUSHOVER-STOPPED" => Some("The pushover curve ends before its last target because no equilibrium was found with smaller steps or farther ahead. The results up to there are valid. It is usually the collapse of the structure; otherwise, change step or give hardening to the steel."),
        "API-W-PATH-STOPPED" => Some("A case of cableNetwork ends before the last factor, displacement, or step asked for, because no equilibrium was found with smaller steps. The points up to there are valid, and stopped says why. Near a limit point, use the control by arc_length, which passes it; with it, use a smaller step."),
        "API-W-RITZ-VECTORS" => Some("The fast nonlinear analysis of timeHistory integrates again with more Ritz vectors and compares displacements, accelerations, and base shear: ritz_error in time_history. The warning appears when the greatest of the three is above ritz_tolerance, or above 0.05 with a number in ritz_vectors, and also when settled is false, because the greatest number of vectors that the engine tries still leaves out part of the motion. Give ritz_tolerance, such as 0.02, instead of ritz_vectors for the engine to choose their number, or leave both out for the direct integration."),
        "API-W-STAGE-STOPPED" => Some("A stage of solids found equilibrium only for a part of its change of load, reached, and its results are those of that part. The stages that go on from it have no results. It is usually the collapse of the body; repeat it with a finer mesh, which collapses sooner. With much less dilatancy than friction the search may also stop well before the collapse: compare it with a dilatancy_angle equal to the friction, use strength_reductions, or give more steps."),
        "API-W-PDELTA-INERTIA" => Some("#78: LDLᵀ inertia with 2×2 blocks uses copysign without a confirmed test; review the stability diagnostic."),
        "API-W-UNCHECKED-SHEAR" => Some("A section of concrete_design finds a shear or a torsion without a web, a tube, or a plain strength for it, or a truss has forces out of its plane or torsion without a section, so the engine does not compare them. unresisted of concrete_members, outside of concrete_trusses, and shear of concrete_slabs and concrete_footings have the values. Give the web, or in shear.plain what the section resists without stirrups, or the section of the truss."),
        "API-W-GROUND-SOLUTION" => Some("A method of the ground has a result that is missing or that should not be trusted. In slopes, doubts lists the forces that the ground cannot give: tension at the base or between slices, a line of thrust outside the mass, or a base too steep at the toe; add a crack at the upper end, or change the surface or the method. reason says why a slope has no factor, a wall no equilibrium, or a column no response."),
        "API-W-GROUND-TENSION" => Some("A bed of shell_beds or member_beds pushes and pulls, and in some load combination it pulls: ground has a negative pressure there. Real ground does not hold the base down, so the slab or beam lifts, and the rest of the base takes more pressure than these results say. The method raft solves each combination with ground in layers that only pushes. With one modulus, give compression_only to the bed and use nonlinearStatic, with the loads that act together in one case. Otherwise, make the slab larger or heavier. With combinations, the engine looks at them and not at the cases alone; in methods of vibration, only when they have static_loads."),
        "API-W-UNCHECKED-WALL" => Some("A wall of retainingWalls has something that the engine does not compare, because its input does not ask for it or lacks what resists it: sliding or bearing in its soil, a part of its concrete, a section, or shear along z in a section. The message lists what is left out. Give the data, or check it apart."),
        "API-W-PASSIVE-FRICTION" => Some("The passive pressure in front of a wall comes from coulomb with a wall_friction above a third of the friction angle. Its flat wedge then resists more than the ground does, on the unsafe side. Lower wall_friction, or give in coefficients the value of a method with curved surfaces."),
        _ => None,
    }
}

/// Integrates model validation and extensions without changing the domain.
fn has_error(diagnostics: &[Diagnostic]) -> bool {
    diagnostics.iter().any(|d| d.severity == "error")
}

fn append_extension_error(diagnostics: &mut Vec<Diagnostic>, error: EngineError) {
    // `run` stops at this error.
    diagnostics.extend(Failure::from(error).1);
}

fn append_geo_input_error(diagnostics: &mut Vec<Diagnostic>, error: impl Into<Diagnostic>) {
    // `run` stops at this error.
    diagnostics.push(error.into());
}

/// Same diagnostic `run` returns for an experimental method without opt-in.
///
/// `run` resolves the method before model validation. Consolidation and soil
/// fixtures that already set `allow_experimental` are unchanged.
fn experimental_diagnostics(e: &input::Execution) -> Option<Vec<Diagnostic>> {
    if e.allow_experimental || e.methods.len() != 1 {
        return None;
    }
    // The registry decides which methods are experimental; no second list here.
    match crate::methods::resolve(e.methods[0], crate::methods::INPUT_CONTRACT, false) {
        Ok(_) => None,
        Err(error) => Some(Failure::from(error).1),
    }
}

/// Diagnostics of the methods that use Kg in the order `run` reaches them.
///
/// Absent for the other analyses. The steps before the method are
/// `build_members`, `model_for_system`, `assemble_members`, and
/// `LinearSystem::from_model_with_diaphragms`. A prescribed node or a diaphragm
/// that fails there is returned before the method's own rejections. A valid
/// diaphragm keeps the same recovery warning `run` records before the method.
fn anticipate_geometric(e: &input::Execution) -> Option<Vec<Diagnostic>> {
    if !matches!(
        e.analyses.first(),
        Some(
            Analysis::PDelta { .. }
                | Analysis::PDeltaCombinations { .. }
                | Analysis::Buckling { .. }
        )
    ) {
        return None;
    }
    if let Err(failure) = divide::check(e.member_parts()) {
        return Some(failure.1);
    }
    let members = match build_members(e, e.member_parts()) {
        Err(failure) => return Some(failure.1),
        Ok(members) => members,
    };
    let model = divide::with_joints(&e.model, &members);
    let model_for_system = match temperature::model_for_system(&model, &members, &e.temperature) {
        Err(error) => return Some(Failure::from(error).1),
        Ok(model) => model,
    };
    let shells = match crate::shells::build(e) {
        Err(error) => return Some(Failure::from(error).1),
        Ok(shells) => shells,
    };
    let contributions = match assemble_elements(&model, &members, &shells) {
        Err(failure) => return Some(failure.1),
        Ok(contributions) => contributions,
    };
    if let Err(error) = linear_system(e, model_for_system.as_ref(), &contributions) {
        return Some(Failure::from(error).1);
    }
    let mut diagnostics = Vec::new();
    if !e.diaphragms.is_empty() {
        diagnostics.push(diagnostic(
            "API-W-DIAPHRAGM-RECOVERY",
            "warning",
            "#84: recuperación con diafragmas sin cobertura de pruebas del dominio; revisar equilibrio y resultados.".into(),
        ));
    }
    match advanced::geometric_gate(e) {
        Ok(()) => (!diagnostics.is_empty()).then_some(diagnostics),
        Err(failure) => {
            diagnostics.extend(failure.1);
            Some(diagnostics)
        }
    }
}

/// Diagnostics `validate` returns. `run` keeps its own order and is not called.
pub(crate) fn diagnostics_for_validate(e: &input::Execution) -> Vec<Diagnostic> {
    if let Some(found) = advanced::single_analysis_diagnostic(e) {
        return vec![found];
    }
    if let Some(found) = experimental_diagnostics(e) {
        return found;
    }
    let mut diagnostics = validation(e);
    // A model, extension, or geo error blocks the checks of the method. That is
    // the guard `run` already has by stopping.
    let blocked = has_error(&diagnostics);
    if blocked {
        return diagnostics;
    }
    // `run` finds the seismic forces before it assembles.
    if let Err(failure) = seismic::resolve(e, None) {
        diagnostics.extend(failure.1);
        return diagnostics;
    }
    if let Some(more) = anticipate_geometric(e) {
        diagnostics.extend(more);
    }
    diagnostics
}

pub(crate) fn validation(e: &input::Execution) -> Vec<Diagnostic> {
    let springs = e.springs.iter().flat_map(|s| &s.nodes);
    let isolators = e.isolators.iter().flat_map(|i| &i.nodes);
    let shells = e.shells.iter().flat_map(|s| &s.nodes);
    let links = e.rigid_links.iter();
    let links = links.flat_map(|l| std::iter::once(&l.master).chain(&l.slaves).map(|n| &n.0));
    let others = springs.chain(isolators).chain(shells).chain(links);
    let attached: std::collections::BTreeSet<_> = others.copied().collect();
    let mut diagnostics: Vec<_> = engine_model::validate(&e.model)
        .into_iter()
        .filter(|d| {
            // The domain model only knows members: a spring, a shell, or a link also connects a node.
            !(d.code == "ENG-E-0004"
                && d.entities.iter().any(
                    |entity| matches!(entity, EntityRef::Node(id) if attached.contains(&id.0)),
                ))
        })
        .map(Diagnostic::from)
        .collect();
    if has_error(&diagnostics) {
        return diagnostics;
    }
    if let Err(error) = crate::extensions::validate(e) {
        append_extension_error(&mut diagnostics, error);
        return diagnostics;
    }
    if let Err(error) = crate::rafts::validate(e) {
        append_extension_error(&mut diagnostics, error);
        return diagnostics;
    }
    if let Err(error) = crate::staged::validate(e) {
        append_extension_error(&mut diagnostics, error);
        return diagnostics;
    }
    if let Err(failure) = spectrum_combinations::validate(e) {
        diagnostics.extend(failure.1);
        return diagnostics;
    }
    if let Err(error) = crate::geo_input::validate(e) {
        append_geo_input_error(&mut diagnostics, error);
        return diagnostics;
    }
    if let Err(error) = crate::concrete_sections::validate(e) {
        append_extension_error(&mut diagnostics, error);
        return diagnostics;
    }
    if let Err(error) = crate::vibration::validate(e) {
        append_extension_error(&mut diagnostics, error);
        return diagnostics;
    }
    match crate::retaining_walls::validate(e) {
        Ok(warnings) => diagnostics.extend(
            warnings
                .into_iter()
                .map(|(code, text)| diagnostic(code, "warning", text)),
        ),
        Err(error) => {
            append_extension_error(&mut diagnostics, error);
            return diagnostics;
        }
    }
    match crate::connections::validate(e) {
        Ok(Some(options)) => {
            if let Err(failure) = connections::rehearse(options) {
                diagnostics.extend(failure.1);
                return diagnostics;
            }
        }
        Ok(None) => {}
        Err(error) => {
            append_extension_error(&mut diagnostics, error);
            return diagnostics;
        }
    }
    if let Err(error) =
        crate::cable_network::validate(e).and_then(|()| crate::power_lines::validate(e))
    {
        append_extension_error(&mut diagnostics, error);
        return diagnostics;
    }
    if let Err(error) = crate::tanks::validate(e) {
        append_extension_error(&mut diagnostics, error);
        return diagnostics;
    }
    if let Err(error) = crate::composite_beams::validate(e) {
        append_extension_error(&mut diagnostics, error);
        return diagnostics;
    }
    if let Err(error) = crate::silos::validate(e) {
        append_extension_error(&mut diagnostics, error);
        return diagnostics;
    }
    if let Err(error) = crate::gravity_dams::validate(e) {
        append_extension_error(&mut diagnostics, error);
        return diagnostics;
    }
    if let Err(error) = crate::masonry::validate(e) {
        append_extension_error(&mut diagnostics, error);
        return diagnostics;
    }
    if let Err(error) = crate::connection_design::validate(e) {
        append_extension_error(&mut diagnostics, error);
        return diagnostics;
    }
    if let Err(error) = crate::masonry_design::validate(e) {
        append_extension_error(&mut diagnostics, error);
        return diagnostics;
    }
    if let Err(error) = crate::load_envelopes::validate(e) {
        append_extension_error(&mut diagnostics, error);
        return diagnostics;
    }
    if let Err(error) = crate::steel_design::validate(e) {
        append_extension_error(&mut diagnostics, error);
        return diagnostics;
    }
    if let Err(error) = crate::steel_members::validate(e) {
        append_extension_error(&mut diagnostics, error);
        return diagnostics;
    }
    for validate in [
        crate::slopes::validate,
        crate::liquefaction::validate,
        crate::sheet_walls::validate,
        crate::site_response::validate,
        crate::record_spectrum::validate,
        crate::soil_tests::validate,
        crate::ground_improvement::validate,
        crate::soil_structure::validate,
    ] {
        if let Err(error) = validate(e) {
            append_extension_error(&mut diagnostics, error);
            return diagnostics;
        }
    }
    if let Err(error) = crate::piles::validate(e) {
        append_extension_error(&mut diagnostics, error);
        return diagnostics;
    }
    if let Err(error) = crate::footings::validate(e) {
        append_extension_error(&mut diagnostics, error);
        return diagnostics;
    }
    if let Err(error) = crate::solids::validate(e) {
        append_extension_error(&mut diagnostics, error);
        return diagnostics;
    }
    if let Err(error) = crate::foundations::validate(e) {
        append_extension_error(&mut diagnostics, error);
        return diagnostics;
    }
    if let Err(error) = crate::concrete_members::validate(e) {
        append_extension_error(&mut diagnostics, error);
        return diagnostics;
    }
    if let Err(error) = crate::member_beds::validate(e) {
        append_extension_error(&mut diagnostics, error);
        return diagnostics;
    }
    let has_temperature = e.temperature.iter().any(|case| !case.is_empty());
    if has_temperature
        || e.self_weight.iter().any(Option::is_some)
        || e.elements.iter().any(|b| {
            b.winkler.is_some()
                || b.offsets != [[0.0; 3]; 2]
                || b.release_i.is_some()
                || b.release_j.is_some()
                || crate::fibers::is(&b.kind)
                || matches!(b.kind.as_str(), "frame2d.winkler" | "frame3d.winkler")
        })
    {
        match build_members(e, 1) {
            Err(failure) => diagnostics.extend(failure.1),
            Ok(members) if has_temperature => {
                if let Err(error) = temperature::with_joint_forces(&e.model, &members) {
                    diagnostics.extend(Failure::from(error).1);
                }
            }
            Ok(_) => {}
        }
    }
    diagnostics.extend(scale::inputs(e));
    diagnostics
}
