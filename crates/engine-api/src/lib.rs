#![forbid(unsafe_code)]
//! Portable facade for validation and analysis of `engine-input/1`.
//!
//! The workspace's only serde/JSON boundary; canonical `results/1` output.
//! See the crate README for scope and SI conventions.
#![deny(missing_docs)]

mod analysis_input;
mod areas;
mod composite_beams;
mod concrete_capacity;
mod concrete_deflections;
mod concrete_footings;
mod concrete_infills;
mod concrete_line;
mod concrete_members;
mod concrete_punching;
mod concrete_sections;
mod concrete_slab_deflections;
mod concrete_slabs;
mod concrete_straps;
mod concrete_trusses;
mod concrete_walls;
mod connection_design;
mod connections;
mod extensions;
mod fibers;
mod footings;
mod foundations;
mod geo_input;
mod ground_improvement;
mod hinges;
/// Embedded translations shared by all public wrappers.
pub mod i18n;
mod input;
mod isolators;
pub use i18n::{
    explain_in, is_reason, localize_diagnostic, localize_diagnostics, localize_document, message,
    message_keys, Lang,
};
mod json;
mod limits;
mod liquefaction;
mod load_envelopes;
pub use geo_input::{
    MAX_CONSOLIDATION_COST, MAX_CONSOLIDATION_SEGMENTS, MAX_CONSOLIDATION_SUBSTEPS,
    MAX_CONSOLIDATION_WORK,
};
mod masonry;
mod masonry_design;
mod methods;
pub use methods::{method_descriptor, method_descriptors, MethodDescriptor, MethodStatus};
mod cable_network;
mod gravity_dams;
mod member_beds;
mod piles;
mod power_lines;
mod query;
mod rafts;
mod record_spectrum;
mod results;
mod retaining_walls;
mod run;
mod sheet_walls;
mod shell_beds;
mod shell_loads;
mod shell_sections;
mod shells;
mod silos;
mod site_response;
mod slopes;
mod soil_structure;
mod soil_tests;
mod solids;
mod staged;
mod steel;
mod steel_design;
mod steel_members;
mod stories;
mod strips;
mod structure;
mod struts;
mod tanks;
mod usage;
mod vibration;
pub use limits::{
    MAX_CASES, MAX_COMBINATIONS, MAX_INPUT_BYTES, MAX_JSON_ARRAY_ITEMS, MAX_JSON_DEPTH, MAX_LOADS,
    MAX_MEMBERS, MAX_NODES, MAX_RESULT_ROWS,
};
pub use query::ResultQuery;
pub use results::connections as connection_results;
pub use results::{
    AnchorLength, BaseForce, BuckledWall, BucklingMode, CableBranch, CableCase, CableCritical,
    CableExtremes, CableForm, CableFormMember, CableFormNode, CableMember, CableMode, CableNetwork,
    CableNode, CablePeak, CablePoint, CapCut, CapForce, CapPerimeter, CapPunching,
    CapPunchingForce, CapSection, CapStress, CapStrut, CapStrutsFailure, CapTie, CapTieUse,
    CaseResults, ChosenBars, ChosenOptions, ChosenStirrups, ChosenTie, ChosenTies,
    CombinationResults, ConcreteBending, ConcreteCapacityShear, ConcreteDeflection,
    ConcreteFooting, ConcreteJoint, ConcreteMember, ConcreteShear, ConcreteSlab, ConcreteStation,
    ConcreteStrap, ConcreteStrapCase, ConcreteStrip, ConcreteTruss, ConcreteWall, ConstantAxial,
    CounterfortMoment, CounterfortSection, CutConcurrent, Drift, DriftRange, ElasticShearAreas,
    Envelope, ExcavationBottom, ExcavationPiping, FiberState, Footing, FootingBearing,
    FootingBending, FootingCase, FootingCheck, FootingContact, FootingCorner, FootingCrack,
    FootingCut, FootingCutForces, FootingDiagram, FootingDistortion, FootingEdge,
    FootingFlexibility, FootingPressure, FootingPullout, FootingPunching, FootingSettlement,
    FootingShear, FootingSpring, FootingSprings, FootingStation, FootingStress, Force, GroundAlong,
    GroundStation, GroupConcrete, GroupResults, HeelPull, HingeMoment, HingeState, HistoryParts,
    HistoryPeak, InfillPart, InfiniteSlope, IsolatorState, JointEccentricity, JointShear,
    JointStrength, JointStress, LineSag, LineSection, LineSpan, LineState, LineSwing, LineTension,
    LineTower, LiquefactionLayer, LiquefactionLowest, LiquefactionProfile, LiquefactionResult,
    MasonryArch, MasonryBuilding, MasonryBuildingPier, MasonryBuildingWall, MasonryCurvePoint,
    MasonryEndForces, MasonryFacade, MasonryGoverning, MasonryInfill, MasonryInfillFrame,
    MasonryMechanism, MasonryModes, MasonryPanel, MasonryPerforatedWall, MasonryPiece, MasonryPier,
    MasonryPierDemand, MasonryPierForces, MasonryPierSize, MasonryResults, MasonrySlenderDemand,
    MasonrySlenderState, MasonrySlenderWall, MasonryStory, MasonryStoryCase, MasonryStrutModes,
    MasonryWallDemand, MasonryWallForces, MasonryWorst, MemberGround, MemberGroundPeaks,
    MemberHistory, MemberPressure, MemberPressurePeak, MemberPressurePeaks, MemberResults,
    MemberShape, Mode, NodeHistory, NodeResults, Participation, PerformancePoint, Pile,
    PileAxialStation, PileBending, PileBlock, PileBlockSettlement, PileBroms, PileBuckling,
    PileBucklingLoad, PileCapacity, PileConcrete, PileCurvePoint, PileDrag, PileExtremes,
    PileForce, PileFriction, PileGroup, PileGroupLoad, PileGroupState, PileLateral, PileMoment,
    PileNeutralPlane, PileSettlement, PileStation, PileTransfer, PileUse, PowerLine, ProppedCase,
    ProppedFoot, ProppedFooting, ProppedMoment, ProppedPressure, ProppedShear, ProppedSpan,
    ProppedSupport, ProppedWall, PunchingPath, PunchingPoint, PushoverCurve, PushoverPoint,
    Reinforcement, ReinforcementBase, ReinforcementLayer, RequiredSteel, ResidualResponse,
    ResistedForces, Results, RetainingBaseAction, RetainingBending, RetainingBreakdown,
    RetainingCoefficients, RetainingCounterforts, RetainingCrack, RetainingCut, RetainingFace,
    RetainingFacePressure, RetainingJoint, RetainingPart, RetainingPressure, RetainingPressures,
    RetainingSegment, RetainingShear, RetainingSlabAction, RetainingSlabStation, RetainingSlabSum,
    RetainingState, RetainingStemAction, RetainingStemStation, RetainingStemSum, RetainingStress,
    RetainingSums, RetainingTip, RetainingTips, RetainingWall, RitzError, SectionTendon,
    SeismicCombination, SeismicForces, ServiceCrack, ServiceStress, ServiceWall, ShapePoint,
    SheetWall, SheetWallEquilibrium, SheetWallGoverning, SheetWallPeaks, SheetWallStage,
    ShellPoint, ShellResults, SiteColumn, SiteLargest, SiteLayer, SiteMotion, SlabChord, SlabCrack,
    SlabCracking, SlabDeflection, SlabMemberCracking, SlabMoment, SlabNodeDeflection, SlabOptions,
    SlabPunching, SlabService, SlabShear, SlabStress, SlabTension, SlabUse, Slope,
    SlopeDisplacement, SlopeDoubt, SlopeLowest, SlopePull, SlopeSlice, SlopeSolution, SlopeStages,
    SlopeState, SoilPressures, SolidDischarge, SolidFlow, SolidFlowPoint, SolidGradient,
    SolidHeatPeak, SolidHeatPoint, SolidHeatRun, SolidHeatState, SolidMesh, SolidReaction,
    SolidReduction, SolidResults, SolidStage, SolidState, SolidStressPeak, SolidStressPoint,
    SolidStresses, SolidTrial, Station, StationBars, StationShear, SteelCheck, SteelMember,
    SteelProfile, SteelSpan, Story, StoryForce, StoryGroup, StoryResults, StoryStiffness,
    StoryTorsion, StrainRange, StrapDiagram, StrapStation, StripResults, StrutForce, SupportForce,
    SupportPeak, TimeHistory, TrussBarForce, TrussNodeUse, TrussOutside, Unresisted, WallPoint,
    WallPressure, WallSection, WallSway,
};
pub use results::{
    BeamPeak, CompositeBeamLoad, CompositeBeamPart, CompositeBeamResults, CompositeBeamStation,
    ConnectorForce, ConnectorStretch,
};
pub use results::{
    BinStation, CaseValue, ControlExtreme, ControlExtremes, ConvectiveMass, DamAction,
    DamCombination, DamCrack, DamGoverning, DamSection, DamStress, DamperHistory, DamperWave,
    ElevatedMode, ElevatedMotion, ElevatedTank, Footfall, FootfallMotion, FootfallNode,
    FootfallPace, FootfallWorst, GravityDam, GroundPressure, GroundResults, GroupEnergy, Harmonic,
    HarmonicMember, HarmonicNode, HarmonicPeak, HingeHistory, HopperState, HopperStation,
    ImpulsiveMass, InfluenceLine, IsolatorHistory, LiquidMotion, LiquidPressure, MovingLoads,
    RaftPressure, RaftResults, RaftSettlement, RaftShell, RandomNode, RandomValues,
    RandomVibration, Silo, SiloHopper, SiloPeak, SiloState, StateHistories, StoryHistory,
    TankCells, TankFilling, TankFlotation, TankLiquid, TankPanel, TankPeak, TankStation, TankWall,
    TankWallCase, TankWave, TrainCrossing, Waves,
};
pub use results::{ColumnBulging, ImprovedLayer, InclusionStation, RigidInclusions, StoneColumns};
pub use results::{
    ColumnShortening, LevelShortening, StageResults, StagedResults, TendonForce, TendonResults,
};
pub use results::{CoupledStructure, GroundSpring, Impedance, SoilStructure};
pub use results::{
    DriftPeak, DriftPeaks, GroundPeaks, GroupPeaks, LinePeaks, LoadEnvelope, NodePeaks, Peaks,
    PressurePeak, PressurePeaks, RowPeaks, ShellPeaks, ShellPointPeaks, StationPeaks, StoryPeaks,
};
pub use results::{RecordSpectrum, SpectrumPoint};
pub use results::{SoilTest, SoilTestAashto, SoilTestUnified, SoilTestValue};
pub use run::{
    exit_code, matrices, run, run_parsed, AnalysisFault, CaseDisplacements, NodeDisplacement,
    Outcome, PreparedLinear, Status,
};
pub use usage::{check_usage, UsageFinding, UsageProblem, UsageReport};
pub use vibration::instants::HingeEnd;
pub use vibration::time_history::DampingState;

pub use engine_core::units::{Dimension, UnitExpression, UnitSystem};
pub use engine_core::Dof;
pub use engine_loads::seismic::TorsionAmplification;
pub use structure::{
    AgeCurve, AgeingMaterial, ConstructionStage, CreepCoefficient, CreepTerm, RelaxationLaw,
    ShorteningOptions, StageCombination, StageLoad, StagedOptions, StagedTendon, Stressing,
    TendonLine, TendonPiece, TendonShape,
};
pub use structure::{
    Consolidation, Control, ControlValue, CrackedConcrete, Crossing, CrossingVibration, Damper,
    DemandRule, DirectIntegration, Directions, EnergyGroup, Excitation, FiberArea, FiberBar,
    FiberPatch, FootfallOptions, FootingBase, GroundLayer, GroundMotion, Gust, Gusts,
    HarmonicFactor, HarmonicLoad, HarmonicOptions, Hinge, HingePoint, HistoryStates, InitialMotion,
    Isolator, IsolatorBehavior, LateralPattern, LocalDamping, MemberBed, MemberOptions, Modes,
    MovingLoadsOptions, NonlinearHistory, PartDamping, PowerDamper, PushoverControl,
    PushoverDemand, PushoverOptions, RaftOptions, RandomCorrelation, RandomSource,
    RandomVibrationOptions, Rayleigh, ReinforcedSection, RibbedSection, SeismicLoad, SeismicShear,
    ShellBars, ShellBed, ShellDeck, ShellLayer, ShellMaterial, ShellRibs, SpatialFiberBar,
    Spectrum, SpectrumCombination, SpectrumOptions, StepHarmonic, StepImpulse, StepRule,
    StiffnessSection, Strip, Structure, TimeForce, TimeHistoryOptions, Train, Walk,
};

use engine_core::{Datum, EntityRef, Severity};
use serde::Serialize;
use serde_json::{json, Value};
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};

/// Boundary failures; topological defects are returned as diagnostics.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "cause")]
pub enum ApiError {
    /// Invalid JSON, fields, types, or input conventions.
    InvalidInput(String),
    /// JSON numeric token that is not a finite binary64 value (overflow, NaN, Infinity).
    NonFiniteNumber(String),
    /// Unit system label not recognized by this contract (only "SI" is accepted).
    UnknownUnit(String),
    /// Unknown input contract or unsupported major version.
    UnsupportedSchema(String),
    /// Schema document not published by this facade.
    UnknownSchema(String),
    /// Code absent from the engine-core catalog.
    UnknownCode(String),
    /// Cooperative cancellation requested between stages.
    Cancelled,
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidInput(s) => write!(f, "InvalidInput: {s}"),
            Self::NonFiniteNumber(s) => write!(f, "NonFiniteNumber: {s}"),
            Self::UnknownUnit(s) => write!(f, "UnknownUnit: {s}"),
            Self::UnsupportedSchema(s) => write!(f, "UnsupportedSchema: {s}"),
            Self::UnknownSchema(s) => write!(f, "UnknownSchema: {s}"),
            Self::UnknownCode(s) => write!(f, "UnknownCode: {s}"),
            Self::Cancelled => f.write_str("Cancelled"),
        }
    }
}

impl std::error::Error for ApiError {}

/// Token reusable by reference, without a runtime, threads, or OS dependency.
/// Once cancelled, it remains cancelled. Can be shared through `Arc`.
#[derive(Debug, Default)]
pub struct CancelToken(AtomicBool);

impl CancelToken {
    /// Creates an initially active token.
    pub const fn new() -> Self {
        Self(AtomicBool::new(false))
    }
    /// Requests a stop at the next checkpoint.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
    /// Checks the request without performing engine work.
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
    fn check(&self) -> Result<(), ApiError> {
        if self.is_cancelled() {
            Err(ApiError::Cancelled)
        } else {
            Ok(())
        }
    }
}

/// Deterministic progress upon completion of a stage, iteration, or mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Progress {
    /// Public operation in progress, `validate` or `run`.
    pub operation: &'static str,
    /// Completed stage; includes gravity/pdeltaIteration/modal/spectrumMode/spectrumDirection,
    /// and timeHistoryStep for each instant of a nonlinear `timeHistory` after the first one.
    pub stage: &'static str,
    /// Completed stages (cases count individually).
    pub completed: usize,
    /// Total stages; P-Delta reserves its maximum and may finish early.
    pub total: usize,
}

/// Serializable diagnostic preserving the domain catalog and context.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Diagnostic {
    /// Domain code ENG-E-xxxx or locally documented API-* code.
    pub code: &'static str,
    /// `info`, `warning`, or `error` as defined by engine-core.
    pub severity: &'static str,
    /// `{kind, id}` entities in domain order.
    pub entities: Vec<Value>,
    /// Domain diagnostic message.
    pub cause: String,
    /// Original context or hint.
    pub hint: Option<String>,
    /// Which limit was passed and its numbers in SI, by name; empty and unwritten if the
    /// message says it all.
    #[serde(skip_serializing_if = "serde_json::Map::is_empty")]
    pub data: serde_json::Map<String, Value>,
}

impl From<engine_core::Diagnostic> for Diagnostic {
    fn from(d: engine_core::Diagnostic) -> Self {
        let mut data = serde_json::Map::new();
        let mut entities = Vec::with_capacity(d.entities.len());
        for entity in d.entities {
            entities.push(match entity {
                EntityRef::Node(id) => json!({"kind": "node", "id": id.0}),
                EntityRef::Member(id) => json!({"kind": "member", "id": id.0}),
                EntityRef::Dof(id) => json!({"kind": "dof", "id": id.0}),
                EntityRef::Case(id) => json!({"kind": "case", "id": id}),
                EntityRef::Law(id) => json!({"kind": "law", "id": id}),
                EntityRef::Datum { name, value } => {
                    let value = match value {
                        Datum::Count(count) => json!(count),
                        Datum::Number(number) => json!(number),
                        Datum::Numbers(numbers) => json!(numbers),
                        Datum::Text(text) => json!(text),
                    };
                    data.insert(name.into(), value);
                    continue;
                }
            });
        }
        Self {
            code: d.code,
            severity: match d.severity {
                Severity::Info => "info",
                Severity::Warning => "warning",
                Severity::Error => "error",
            },
            entities,
            cause: d.message,
            hint: d.hint,
            data,
        }
    }
}

/// Engine version in this workspace and contracts recognized by the facade.
pub fn version() -> Value {
    json!({"engine_version": env!("CARGO_PKG_VERSION"),
        "contracts": ["engine-input/1", "results/1"]})
}

/// Actual capabilities: static, P-Delta, modal, spectrum, time history, pushover, linear buckling,
/// and combinations.
/// `engine` indicates presence in engine-analysis; `run` indicates facade support.
/// `method_descriptors` publishes status, contracts, and evidence from the SDK registry;
/// pDelta is Stable and enabled by default. pDeltaCombinations, nonlinearStatic, soilProfile,
/// consolidation1d, concreteSections, compositeBeams, retainingWalls, connections, cableNetwork, powerLines, tanks, silos, gravityDams, masonry, steelMembers, slopes, liquefaction, sheetWalls, siteResponse, recordSpectrum, soilTests, groundImprovement, soilStructure, piles, footings, and solids are Experimental until ENG-VAL-006. buckling.linear is
/// Experimental while ENG-ANL-006 stays unsigned and its page citation stays
/// unknown. Experimental methods require options.allow_experimental = true.
pub fn capabilities() -> Value {
    let mut capabilities = json!({
        "run": true,
        "operations": ["version", "capabilities", "schema", "explain", "validate", "run", "prepare",
            "check_usage", "matrices"],
        "schemas": {"engine-input/1": {"validate": true}, "results/1": {"emit": true},
            "validate-report/1": {"emit": true}, "matrices/1": {"emit": true}},
        "validation": "topology",
        "combinations": {"run": true},
        "elements": run::element_kinds(),
        "laws": extensions::law_kinds(),
        "end_releases": ["frame2d.euler_elastic", "frame3d.euler_elastic"],
        "methods": {}
    });
    match method_descriptors() {
        Ok(descriptors) => {
            // Methods selectable in analyses[]; combinations consumes results/1 instead.
            for descriptor in descriptors
                .iter()
                .filter(|d| d.input_schema == "engine-input/1")
            {
                capabilities["methods"][&descriptor.workflow.method_id] =
                    json!({"engine": true, "run": true});
            }
            capabilities["method_descriptors"] = json!(descriptors);
        }
        Err(error) => {
            capabilities["run"] = json!(false);
            capabilities["registry_error"] = json!(error.to_string());
            capabilities["method_descriptors"] = json!([]);
        }
    }
    capabilities
}

// Single registry: adding a schema here exposes it and includes it in publication.
const SCHEMAS: &[(&str, &str)] = &[
    (
        "engine-input/1",
        include_str!("../schemas/engine-input-1.json"),
    ),
    ("results/1", include_str!("../schemas/results-1.json")),
    (
        "validate-report/1",
        include_str!("../schemas/validate-report-1.json"),
    ),
    (
        "capabilities/1",
        include_str!("../schemas/capabilities-1.json"),
    ),
    (
        "method-descriptor/1",
        include_str!("../schemas/method-descriptor-1.json"),
    ),
    (
        "engine-usage/1",
        include_str!("../schemas/engine-usage-1.json"),
    ),
    (
        "usage-report/1",
        include_str!("../schemas/usage-report-1.json"),
    ),
    ("matrices/1", include_str!("../schemas/matrices-1.json")),
];

/// Lists all kinds supported by `schema()`, in registry order.
pub fn schema_kinds() -> impl ExactSizeIterator<Item = &'static str> {
    SCHEMAS.iter().map(|(kind, _)| *kind)
}

/// Returns a static JSON Schema document (Draft 2020-12), without I/O or network access.
/// Supported kinds are listed by `schema_kinds()`.
pub fn schema(kind: &str) -> Result<&'static str, ApiError> {
    SCHEMAS
        .iter()
        .find_map(|(name, document)| (*name == kind).then_some(*document))
        .ok_or_else(|| ApiError::UnknownSchema(kind.into()))
}

/// Returns the unchanged English explanation for a stable domain or API code.
pub fn explain(code: &str) -> Result<&'static str, ApiError> {
    explain_in(code, Lang::En)
}

/// Deterministic compact JSON: recursively sorted keys and -0.0 → +0.0.
/// Preserves array order and round-trip f64 floats; this is not RFC 8785.
/// Rejects duplicate keys, NaN/Inf, overflow, and documents with trailing text.
/// Applies public input limits before building the JSON tree.
/// Lexical integers require |n| <= 2^53-1 (the JCS/binary64 safe range).
pub fn canonical_json(input_json: &str) -> Result<String, ApiError> {
    json::canonical(input_json)
}

/// RFC 8785 SHA-256 input fingerprint, identical to `results/1.input_sha256`.
/// Applies the same strict parsing and limits as `run`, without running physics.
/// Rejects integer literals outside ±(2^53-1) before converting to binary64.
/// Does not use the custom `canonical_json` serialization as the preimage.
pub fn input_sha256(input_json: &str) -> Result<String, ApiError> {
    fingerprint_value(&json::parse(input_json)?)
}

fn fingerprint_value(value: &Value) -> Result<String, ApiError> {
    // mamut_canon first copies the value to write its numbers as binary64. `json::parse` only
    // lets through integers that already print the same, so the bytes are those without a copy.
    json_canon::to_vec(value)
        .map(|bytes| mamut_canon::sha256_hex(&bytes))
        .map_err(|e| ApiError::InvalidInput(format!("RFC 8785 fingerprint: {e}")))
}

/// Validates the contract, conventions, and topology; does not check stability.
/// Parsing/contract failures are `Err`; model defects are `Ok` diagnostics.
/// Where `run` already rejects before the solver, these diagnostics use the
/// same code, text, and order. `run` itself is unchanged.
pub fn validate(input_json: &str) -> Result<Vec<Diagnostic>, ApiError> {
    validate_with(input_json, &CancelToken::new(), |_| {})
}

/// Variant with cancellation and a synchronous callback between complete stages.
/// Checks before starting and before/after each callback, including the last one.
/// Parsing, mapping, and the domain validator are indivisible stages.
pub fn validate_with(
    input_json: &str,
    cancel: &CancelToken,
    mut progress: impl FnMut(Progress),
) -> Result<Vec<Diagnostic>, ApiError> {
    cancel.check()?;
    let value = json::parse(input_json)?;
    let contract = value
        .get("schema")
        .and_then(Value::as_str)
        .ok_or_else(|| ApiError::InvalidInput("schema is required and must be text".into()))?;
    if contract != "engine-input/1" {
        return Err(ApiError::UnsupportedSchema(contract.into()));
    }
    checkpoint(cancel, &mut progress, "parse", 1)?;
    let execution = input::decode(value)?;
    checkpoint(cancel, &mut progress, "model", 2)?;
    let diagnostics = run::diagnostics_for_validate(&execution);
    checkpoint(cancel, &mut progress, "topology", 3)?;
    Ok(diagnostics)
}

fn checkpoint(
    cancel: &CancelToken,
    progress: &mut impl FnMut(Progress),
    stage: &'static str,
    completed: usize,
) -> Result<(), ApiError> {
    cancel.check()?;
    progress(Progress {
        operation: "validate",
        stage,
        completed,
        total: 3,
    });
    cancel.check()
}
