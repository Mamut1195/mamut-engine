//! Domain extension over mamut-workflow descriptors and factories.
use crate::{input::Execution, run, ApiError};
use mamut_workflow::{
    ContractId, MethodCatalog, MethodDimensions, MethodFactory, MethodRegistry, MethodSelectionV1,
    NumericParameters, ProfileContract, QuantityDescriptor, SlotContract, WorkflowCompiler,
    WorkflowDefinitionV1,
};
use serde::Serialize;

pub(crate) const INPUT_CONTRACT: &str = "urn:mamut:engine:engine-input:1.0.0";
pub(crate) const RESULTS_CONTRACT: &str = "urn:mamut:engine:results:1.0.0";
const SLOT: &str = "engine_method";
const PROFILE: &str = "engine.run";

/// Method maturity in the facade; does not certify every possible model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum MethodStatus {
    /// Requires explicit consent in the job options.
    Experimental,
    /// Enabled by default with benchmark evidence within its scope.
    Stable,
    /// Has the specified analytical fixtures, within its scope.
    Validated,
    /// Retained for compatibility; its evidence explains the replacement.
    Deprecated,
}

/// method-descriptor/1 descriptor: SDK registration plus Engine evidence.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MethodDescriptor {
    /// Discovery document version.
    pub schema: &'static str,
    /// Generic descriptor registered in mamut-workflow, without duplicating its model.
    pub workflow: mamut_workflow::MethodDescriptor,
    /// Method maturity and enablement policy.
    pub status: MethodStatus,
    /// JSON contract consumed by the adapter.
    pub input_schema: &'static str,
    /// JSON contract produced by the adapter.
    pub output_schema: &'static str,
    /// Paths to first-party tests/fixtures delimiting validation coverage.
    pub fixtures: Vec<&'static str>,
    /// Citations of first-party derivations, with their sections; no external attributions.
    pub citations: Vec<&'static str>,
    /// Paths to clean-room logs for the method and registry.
    pub provenance: Vec<&'static str>,
}

pub(crate) struct EngineMethod {
    descriptor: MethodDescriptor,
    pub execute: Runner,
    pub budget: fn(&Execution) -> usize,
}

fn contract(text: &str) -> Result<ContractId, ApiError> {
    ContractId::parse(text).map_err(|e| ApiError::InvalidInput(e.to_string()))
}

fn dimensions() -> MethodDimensions {
    // Complete documents are transported. SI quantities and their units
    // remain in engine-input/1 and results/1; they are not scalar SDK ports.
    MethodDimensions {
        inputs: vec![QuantityDescriptor::new("document", "1", "1")],
        outputs: vec![QuantityDescriptor::new("document", "1", "1")],
    }
}

fn registry() -> Result<MethodRegistry<EngineMethod>, ApiError> {
    let mut registry = MethodRegistry::new();
    let factories: [MethodFactory<EngineMethod>; 40] = [
        linear_static,
        combinations,
        pdelta,
        pdelta_combinations,
        modal,
        spectrum,
        time_history,
        nonlinear,
        pushover,
        soil,
        consolidation,
        concrete_sections,
        retaining_walls,
        connections,
        cable_network,
        power_lines,
        tanks,
        silos,
        gravity_dams,
        masonry,
        steel_members,
        slopes,
        liquefaction,
        sheet_walls,
        site_response,
        piles,
        solids,
        buckling,
        harmonic,
        random_vibration,
        moving_loads,
        footfall,
        raft,
        staged_construction,
        composite_beams,
        footings,
        record_spectrum,
        soil_tests,
        ground_improvement,
        soil_structure,
    ];
    for factory in factories {
        let method = factory(&NumericParameters::new()).map_err(ApiError::InvalidInput)?;
        registry
            .register(method.descriptor.workflow, factory)
            .map_err(|e| ApiError::InvalidInput(format!("Engine registry: {e}")))?;
    }
    Ok(registry)
}

/// Descriptors in the deterministic order of the actual mamut-workflow registry.
pub fn method_descriptors() -> Result<Vec<MethodDescriptor>, ApiError> {
    let registry = registry()?;
    registry
        .descriptors()
        .into_iter()
        .map(|descriptor| {
            registry
                .create(descriptor, &NumericParameters::new())
                .map(|product| product.instance.descriptor)
                .map_err(|e| ApiError::InvalidInput(e.to_string()))
        })
        .collect()
}

/// Resolves the id and contract URN (domain, name, and major version), applying policy.
/// Compatible minor/patch versions follow the SDK compiler rules.
/// Does not run calculations or convert engine-input/1 to a workflow format.
pub fn method_descriptor(
    method_id: &str,
    input_contract: &str,
    allow_experimental: bool,
) -> Result<MethodDescriptor, ApiError> {
    Ok(resolve(method_id, input_contract, allow_experimental)?.descriptor)
}

pub(crate) fn resolve(
    method_id: &str,
    input_contract: &str,
    allow_experimental: bool,
) -> Result<EngineMethod, ApiError> {
    let registry = registry()?;
    let profile = ProfileContract {
        profile: PROFILE.into(),
        version: 1,
        slots: vec![SlotContract {
            capability_slot: SLOT.into(),
            dimensions: dimensions(),
            consumes: vec![contract(input_contract)?],
            produces: vec![contract(RESULTS_CONTRACT)?],
        }],
    };
    let definition = WorkflowDefinitionV1 {
        profile: PROFILE.into(),
        version: 1,
        steps: vec![MethodSelectionV1 {
            capability_slot: SLOT.into(),
            method_id: method_id.into(),
            method_version: 1,
            parameters: NumericParameters::new(),
        }],
    };
    let plan = WorkflowCompiler::new(&registry, profile)
        .compile(&definition)
        .map_err(|e| ApiError::InvalidInput(format!("Method {method_id}: {e}")))?;
    let method = plan
        .steps
        .into_iter()
        .next()
        .ok_or_else(|| ApiError::InvalidInput("Engine plan has no method".into()))?
        .instance;
    enforce_policy(&method.descriptor, allow_experimental)?;
    Ok(method)
}

fn enforce_policy(descriptor: &MethodDescriptor, allow_experimental: bool) -> Result<(), ApiError> {
    if descriptor.status == MethodStatus::Experimental && !allow_experimental {
        let method_id = &descriptor.workflow.method_id;
        return Err(ApiError::InvalidInput(format!(
            "Experimental method {method_id}: requires options.allow_experimental = true"
        )));
    }
    Ok(())
}

type StructuralRunner = for<'a> fn(run::MethodContext<'a>) -> Result<(), run::Failure>;
type StandaloneRunner = fn(
    &Execution,
    &crate::CancelToken,
    &mut dyn FnMut(crate::Progress),
    &mut serde_json::Value,
    usize,
) -> Result<(), run::Failure>;
#[derive(Clone, Copy)]
pub(crate) enum Runner {
    Structural(StructuralRunner),
    Standalone(StandaloneRunner),
}
impl EngineMethod {
    pub fn run(&self, context: run::MethodContext<'_>) -> Result<(), run::Failure> {
        match self.execute {
            Runner::Structural(execute) => execute(context),
            Runner::Standalone(execute) => execute(
                context.execution,
                context.cancel,
                context.progress,
                context.document,
                context.total,
            ),
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn builtin(
    id: &str,
    status: MethodStatus,
    input_schema: &'static str,
    execute: Runner,
    budget: fn(&Execution) -> usize,
    fixture: &'static str,
    citation: &'static str,
    provenance: &'static str,
) -> Result<EngineMethod, String> {
    let consumes = if input_schema == "engine-input/1" {
        INPUT_CONTRACT
    } else {
        RESULTS_CONTRACT
    };
    Ok(EngineMethod {
        descriptor: MethodDescriptor {
            schema: "method-descriptor/1",
            workflow: mamut_workflow::MethodDescriptor {
                method_id: id.into(),
                method_version: 1,
                capability_slot: SLOT.into(),
                dimensions: dimensions(),
                consumes: vec![ContractId::parse(consumes).map_err(|e| e.to_string())?],
                produces: vec![ContractId::parse(RESULTS_CONTRACT).map_err(|e| e.to_string())?],
                // Mechanical options are typed in the consumed document;
                // they are not duplicated as workflow NumericParameters.
                parameters: vec![],
                failure: None,
            },
            status,
            input_schema,
            output_schema: "results/1",
            fixtures: vec![fixture],
            citations: vec![citation],
            provenance: vec![
                provenance,
                "provenance/ENG-API-001.md",
                "provenance/ENG-CORE-006.md",
            ],
        },
        execute,
        budget,
    })
}

fn linear_static(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "linearStatic", MethodStatus::Validated, "engine-input/1",
        Runner::Structural(run::static_linear::execute), run::static_linear::budget,
        "crates/engine-api/fixtures/input/valid/cantilever-linear-static.json",
        "provenance/ENG-API-001.md · Incremento 2a: equilibrio e integración del voladizo y viga apoyada",
        "provenance/ENG-ANL-001.md",
    )
}
fn combinations(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "combinations", MethodStatus::Validated, "results/1",
        Runner::Structural(run::static_linear::combinations), run::static_linear::budget,
        "crates/engine-api/fixtures/input/valid/beam-combination.json",
        "provenance/ENG-API-001.md · Incremento 2a: superposición 1,2D+1,6L y restricciones de prescritos",
        "provenance/ENG-RES-001.md",
    )
}
fn pdelta(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "pDelta", MethodStatus::Stable, "engine-input/1",
        Runner::Structural(run::advanced::pdelta), run::advanced::pdelta_budget,
        "crates/engine-api/fixtures/input/valid/p-delta.json",
        "provenance/ENG-CORE-006.md · MAM-582: ENG-BENCH-002 (PR #132), provenance/ENG-BENCH-002.md; AISC 360-16 Comm. C2 casos 1 y 2; error ≤0.27%, tolerancias 3% M / 5% Δ; límites #78/#84",
        "provenance/ENG-ANL-003.md",
    )
}
fn pdelta_combinations(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "pDeltaCombinations",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Structural(run::pdelta_combinations::execute),
        run::pdelta_combinations::budget,
        "crates/engine-api/fixtures/input/valid/p-delta-combinations.json",
        "provenance/ENG-ANL-013.md · Viga-columna exacta y marco con el axil del vuelco",
        "provenance/ENG-ANL-013.md",
    )
}
fn modal(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "modal",
        MethodStatus::Validated,
        "engine-input/1",
        Runner::Structural(run::advanced::modal),
        run::advanced::modal_budget,
        "crates/engine-api/fixtures/input/valid/modal-single-dof.json",
        "provenance/ENG-API-001.md · Incremento 2c: oscilador axial, omega²=k/m y participación",
        "provenance/ENG-ANL-002.md",
    )
}
fn spectrum(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "responseSpectrum",
        MethodStatus::Validated,
        "engine-input/1",
        Runner::Structural(run::advanced::spectrum),
        run::advanced::spectrum_budget,
        "crates/engine-api/fixtures/input/valid/response-spectrum.json",
        "provenance/ENG-API-001.md · Incremento 2c: q=Gamma Sa/omega², u=Sa/omega² y V=m Sa",
        "provenance/ENG-ANL-004.md",
    )
}
fn time_history(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "timeHistory",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Structural(run::advanced::time_history),
        run::advanced::time_history_budget,
        "crates/engine-api/fixtures/input/valid/time-history.json",
        "provenance/ENG-ANL-009.md · Oscilador con registro lineal por tramos e integral de Duhamel",
        "provenance/ENG-ANL-009.md",
    )
}

fn harmonic(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "harmonic",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Structural(run::vibration::harmonic::execute),
        run::vibration::budget,
        "crates/engine-api/fixtures/input/valid/harmonic.json",
        "provenance/ENG-ANL-015.md · Oscilador con fuerza armónica: amplitud y fase exactas",
        "provenance/ENG-ANL-015.md",
    )
}

fn random_vibration(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "randomVibration",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Structural(run::vibration::random_vibration::execute),
        run::vibration::budget,
        "crates/engine-api/fixtures/input/valid/random-vibration.json",
        "provenance/ENG-ANL-015.md · Oscilador con ruido blanco: varianza exacta",
        "provenance/ENG-ANL-015.md",
    )
}

fn moving_loads(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "movingLoads",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Structural(run::vibration::moving_loads::execute),
        run::vibration::budget,
        "crates/engine-api/fixtures/input/valid/moving-loads.json",
        "provenance/ENG-ANL-015.md · Fuerza que recorre una viga simple: serie exacta",
        "provenance/ENG-ANL-015.md",
    )
}

fn footfall(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "footfall",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Structural(run::vibration::footfall::execute),
        run::vibration::budget,
        "crates/engine-api/fixtures/input/valid/footfall.json",
        "provenance/ENG-ANL-015.md · Oscilador con armónicos desde el reposo: solución exacta",
        "provenance/ENG-ANL-015.md",
    )
}

fn raft(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "raft",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Structural(run::raft::execute),
        run::raft::budget,
        "crates/engine-api/fixtures/input/valid/raft.json",
        "provenance/ENG-ELM-015.md · Losa y terreno por capas con los mismos asientos y sin tracción",
        "provenance/ENG-ELM-015.md",
    )
}

fn staged_construction(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "stagedConstruction",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Structural(run::staged::execute),
        run::staged::budget,
        "crates/engine-api/fixtures/input/valid/staged-construction.json",
        "provenance/ENG-ANL-019.md · Etapas, fluencia y retracción por superposición, y tendones",
        "provenance/ENG-ANL-019.md",
    )
}

fn nonlinear(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "nonlinearStatic",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Structural(run::nonlinear::execute),
        run::nonlinear::budget,
        "crates/engine-api/fixtures/input/valid/sfc010-steel.json",
        "provenance/ENG-SFC-010.md · Equilibrio de resortes e historia cinemática",
        "provenance/ENG-SFC-010.md",
    )
}
fn pushover(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "pushover",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Structural(run::pushover::execute),
        run::pushover::budget,
        "crates/engine-api/fixtures/input/valid/pushover-column.json",
        "provenance/ENG-ANL-010.md · Columna elástica con axil y articulación plástica: H L + P Δ = Mp",
        "provenance/ENG-ANL-010.md",
    )
}
fn soil(_: &NumericParameters) -> Result<EngineMethod, String> {
    let method = builtin(
        "soilProfile",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Standalone(run::geo::execute),
        run::geo::budget,
        "crates/engine-api/fixtures/input/valid/sfc010-soil.json",
        "provenance/ENG-SFC-010.md · Perfil hidrostático estratificado",
        "provenance/ENG-GEO-001.md",
    )?;
    Ok(method)
}
fn consolidation(_: &NumericParameters) -> Result<EngineMethod, String> {
    let method = builtin(
        "consolidation1d",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Standalone(run::geo::execute),
        run::geo::budget,
        "crates/engine-api/fixtures/input/valid/sfc010-consolidation.json",
        "provenance/ENG-SFC-010.md · Serie de Terzaghi U(Tv)",
        "provenance/ENG-GEO-006.md",
    )?;
    Ok(method)
}
fn concrete_sections(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "concreteSections",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Standalone(run::concrete_sections::execute),
        run::concrete_sections::budget,
        "crates/engine-api/fixtures/input/valid/concrete-sections.json",
        "provenance/ENG-SEC-004.md · Equilibrio de la sección, celosía de bielas y tubo de pared delgada",
        "provenance/ENG-SEC-004.md",
    )
}
fn retaining_walls(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "retainingWalls",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Standalone(run::retaining_walls::execute),
        run::retaining_walls::budget,
        "crates/engine-api/fixtures/input/valid/retaining-walls.json",
        "provenance/ENG-GEO-016.md · Equilibrio del muro, del alzado, de la base y de la llave",
        "provenance/ENG-GEO-016.md",
    )
}
fn connections(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "connections",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Standalone(run::connections::execute),
        run::connections::budget,
        "crates/engine-api/fixtures/input/valid/connections.json",
        "provenance/ENG-CNX-001.md · Equilibrio de grupos, placas y uniones, y ejemplos publicados",
        "provenance/ENG-CNX-001.md",
    )
}
fn cable_network(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "cableNetwork",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Standalone(run::cable_network::execute),
        run::cable_network::budget,
        "crates/engine-api/fixtures/input/valid/cable-network.json",
        "provenance/ENG-ELM-013.md · Catenaria, barra, equilibrio y formas",
        "provenance/ENG-ELM-013.md",
    )
}
fn power_lines(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "powerLines",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Standalone(run::power_lines::execute),
        run::power_lines::budget,
        "crates/engine-api/fixtures/input/valid/power-lines.json",
        "provenance/ENG-ELM-013.md · Catenaria y líneas",
        "provenance/ENG-ELM-013.md",
    )
}
fn tanks(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "tanks",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Standalone(run::tanks::execute),
        run::tanks::budget,
        "crates/engine-api/fixtures/input/valid/tanks.json",
        "provenance/ENG-HYD-001.md · Ecuaciones de la lámina, masas de Housner y equilibrio de las celdas",
        "provenance/ENG-HYD-001.md",
    )
}
fn composite_beams(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "compositeBeams",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Standalone(run::composite_beams::execute),
        run::composite_beams::budget,
        "crates/engine-api/fixtures/input/valid/composite-beams.json",
        "provenance/ENG-SEC-013.md · Viga de dos partes con deslizamiento, por elementos finitos",
        "provenance/ENG-SEC-013.md",
    )
}
fn silos(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "silos",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Standalone(run::silos::execute),
        run::silos::budget,
        "crates/engine-api/fixtures/input/valid/silos.json",
        "provenance/ENG-HYD-001.md · Equilibrio de la rebanada en el silo y la tolva",
        "provenance/ENG-HYD-001.md",
    )
}
fn gravity_dams(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "gravityDams",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Standalone(run::gravity_dams::execute),
        run::gravity_dams::budget,
        "crates/engine-api/fixtures/input/valid/gravity-dams.json",
        "provenance/ENG-HYD-001.md · Equilibrio de la presa, de la grieta y de los paramentos",
        "provenance/ENG-HYD-001.md",
    )
}
fn masonry(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "masonry",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Standalone(run::masonry::execute),
        run::masonry::budget,
        "crates/engine-api/fixtures/input/valid/masonry.json",
        "provenance/ENG-MPO-001.md · Equilibrio de muros, edificios, rellenos y fachadas",
        "provenance/ENG-MPO-001.md",
    )
}
fn steel_members(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "steelMembers",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Standalone(run::steel_members::execute),
        run::steel_members::budget,
        "crates/engine-api/fixtures/input/valid/steel-members.json",
        "provenance/ENG-STL-001.md · Pandeo de barras, plastificación y curvas de resistencia",
        "provenance/ENG-STL-001.md",
    )
}
fn slopes(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "slopes",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Standalone(run::slopes::execute),
        run::slopes::budget,
        "crates/engine-api/fixtures/input/valid/slopes.json",
        "provenance/ENG-GEO-018.md · Apartado 1, equilibrio límite de taludes",
        "provenance/ENG-GEO-018.md",
    )
}
fn liquefaction(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "liquefaction",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Standalone(run::liquefaction::execute),
        run::liquefaction::budget,
        "crates/engine-api/fixtures/input/valid/liquefaction.json",
        "provenance/ENG-GEO-018.md · Apartado 2, procedimiento simplificado de licuefacción",
        "provenance/ENG-GEO-018.md",
    )
}
fn sheet_walls(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "sheetWalls",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Standalone(run::sheet_walls::execute),
        run::sheet_walls::budget,
        "crates/engine-api/fixtures/input/valid/sheet-walls.json",
        "provenance/ENG-GEO-018.md · Apartado 3, pantallas por equilibrio límite y sobre muelles",
        "provenance/ENG-GEO-018.md",
    )
}
fn site_response(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "siteResponse",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Standalone(run::site_response::execute),
        run::site_response::budget,
        "crates/engine-api/fixtures/input/valid/site-response.json",
        "provenance/ENG-GEO-018.md · Apartado 4, método lineal equivalente",
        "provenance/ENG-GEO-018.md",
    )
}
fn record_spectrum(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "recordSpectrum",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Standalone(run::record_spectrum::execute),
        run::record_spectrum::budget,
        "crates/engine-api/fixtures/input/valid/record-spectrum.json",
        "provenance/ENG-ANL-015.md · Apartado 10, espectro de un registro",
        "provenance/ENG-ANL-015.md",
    )
}
fn soil_tests(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "soilTests",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Standalone(run::soil_tests::execute),
        run::soil_tests::budget,
        "crates/engine-api/fixtures/input/valid/soil-tests.json",
        "provenance/ENG-GEO-025.md · Apartado 2, fórmulas y fuentes",
        "provenance/ENG-GEO-025.md",
    )
}
fn ground_improvement(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "groundImprovement",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Standalone(run::ground_improvement::execute),
        run::ground_improvement::budget,
        "crates/engine-api/fixtures/input/valid/ground-improvement.json",
        "provenance/ENG-GEO-027.md · Apartados 1 a 4, fórmulas y fuentes",
        "provenance/ENG-GEO-027.md",
    )
}
fn soil_structure(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "soilStructure",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Standalone(run::soil_structure::execute),
        run::soil_structure::budget,
        "crates/engine-api/fixtures/input/valid/soil-structure.json",
        "provenance/ENG-GEO-029.md · Apartados 1 y 2, fórmulas y fuentes",
        "provenance/ENG-GEO-029.md",
    )
}
fn piles(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "piles",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Standalone(run::piles::execute),
        run::piles::budget,
        "crates/engine-api/fixtures/input/valid/piles.json",
        "provenance/ENG-GEO-017.md · Capacidad, transferencia de carga, flexión, grupo y encepado",
        "provenance/ENG-GEO-017.md",
    )
}
fn footings(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "footings",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Standalone(run::footings::execute),
        run::footings::budget,
        "crates/engine-api/fixtures/input/valid/footings.json",
        "provenance/ENG-GEO-020.md · Zapatas con fuerzas dadas",
        "provenance/ENG-GEO-020.md",
    )
}
fn solids(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "solids",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Standalone(run::solids::execute),
        run::solids::budget,
        "crates/engine-api/fixtures/input/valid/solids.json",
        "provenance/ENG-ELM-014.md · Elementos sólidos, filtración, calor y plasticidad",
        "provenance/ENG-ELM-014.md",
    )
}
fn buckling(_: &NumericParameters) -> Result<EngineMethod, String> {
    builtin(
        "buckling.linear",
        MethodStatus::Experimental,
        "engine-input/1",
        Runner::Structural(run::advanced::buckling),
        run::advanced::buckling_budget,
        "crates/engine-api/tests/buckling.rs",
        "provenance/ENG-ANL-006.md · EI w'''' + P w'' = 0; Timoshenko–Gere page and table: UNKNOWN",
        "provenance/ENG-ANL-006.md",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn experimental_policy_requires_opt_in_and_preserves_other_statuses() {
        let mut descriptor = pdelta(&NumericParameters::new()).unwrap().descriptor;
        descriptor.workflow.method_id = "testExperimental".into();
        descriptor.status = MethodStatus::Experimental;
        let error = enforce_policy(&descriptor, false).unwrap_err();
        assert!(matches!(error, ApiError::InvalidInput(_)));
        let cause = error.to_string();
        for expected in [
            "testExperimental",
            "Experimental",
            "options.allow_experimental = true",
        ] {
            assert!(cause.contains(expected), "{cause}");
        }
        assert!(enforce_policy(&descriptor, true).is_ok());
        for status in [
            MethodStatus::Stable,
            MethodStatus::Validated,
            MethodStatus::Deprecated,
        ] {
            descriptor.status = status;
            assert!(enforce_policy(&descriptor, false).is_ok());
            assert!(enforce_policy(&descriptor, true).is_ok());
        }
    }
}
