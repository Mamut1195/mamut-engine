//! Typed reading of `results/1`.
pub mod connections;

use crate::ApiError;
use engine_core::math;
use engine_core::units::{Dimension, UnitExpression, UnitSystem};
use engine_core::Dof;
use serde::Deserialize;

mod envelopes;
pub use envelopes::*;

mod hydro;
pub use hydro::{
    BinStation, CaseValue, ConvectiveMass, DamAction, DamCombination, DamCrack, DamGoverning,
    DamSection, DamStress, ElevatedMode, ElevatedMotion, ElevatedTank, GravityDam, HopperState,
    HopperStation, ImpulsiveMass, LiquidMotion, LiquidPressure, Silo, SiloHopper, SiloPeak,
    SiloState, TankCells, TankFilling, TankFlotation, TankLiquid, TankPanel, TankPeak, TankStation,
    TankWall, TankWallCase, TankWave,
};

mod masonry;
pub use masonry::*;

mod raft;
pub use raft::{RaftPressure, RaftResults, RaftSettlement, RaftShell};

mod composite;
mod solids;
mod staged;
pub use composite::{
    BeamPeak, CompositeBeamLoad, CompositeBeamPart, CompositeBeamResults, CompositeBeamStation,
    ConnectorForce, ConnectorStretch,
};
pub use solids::*;
pub use staged::{
    ColumnShortening, LevelShortening, StageResults, StagedResults, TendonForce, TendonResults,
};

mod vibration;
pub use vibration::{
    ControlExtreme, ControlExtremes, DamperHistory, DamperWave, Footfall, FootfallMotion,
    FootfallNode, FootfallPace, FootfallWorst, GroupEnergy, Harmonic, HarmonicMember, HarmonicNode,
    HarmonicPeak, HingeHistory, InfluenceLine, IsolatorHistory, MovingLoads, RandomNode,
    RandomValues, RandomVibration, StateHistories, StoryHistory, TrainCrossing, Waves,
};

/// Complete results of an analysis, in the units of the structure. Lists that the method
/// does not produce are empty.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Results {
    /// One entry per load case.
    pub cases: Vec<CaseResults>,
    /// One entry per combination; in `p_delta`, `pDelta` has gravity and lateral together.
    pub combinations: Vec<CombinationResults>,
    /// Vibration modes, by ascending frequency.
    pub modes: Vec<Mode>,
    /// Response spectrum: one per direction and, last, their combination.
    pub envelopes: Vec<Envelope>,
    /// Stories of the model, with their mass and centers.
    #[serde(default)]
    pub stories: Vec<Story>,
    /// Equivalent lateral forces, one per case with a seismic load.
    #[serde(default)]
    pub seismic_loads: Vec<SeismicForces>,
    /// Static loads together with a response spectrum, one per combination asked for.
    #[serde(default)]
    pub seismic_combinations: Vec<SeismicCombination>,
    /// Envelopes of [`Structure::load_envelope`], in the order asked.
    ///
    /// [`Structure::load_envelope`]: crate::Structure::load_envelope
    #[serde(default)]
    pub load_envelopes: Vec<LoadEnvelope>,
    /// Members of [`Structure::concrete_design`] with their sections, in the order asked.
    ///
    /// [`Structure::concrete_design`]: crate::Structure::concrete_design
    #[serde(default)]
    pub concrete_members: Vec<ConcreteMember>,
    /// Walls of [`Structure::concrete_design`], one per wall and story.
    ///
    /// [`Structure::concrete_design`]: crate::Structure::concrete_design
    #[serde(default)]
    pub concrete_walls: Vec<ConcreteWall>,
    /// Strips of [`Structure::concrete_design`], in the order it asks for.
    ///
    /// [`Structure::concrete_design`]: crate::Structure::concrete_design
    #[serde(default)]
    pub concrete_strips: Vec<ConcreteStrip>,
    /// Trusses of [`Structure::concrete_design`], one per truss and strip.
    ///
    /// [`Structure::concrete_design`]: crate::Structure::concrete_design
    #[serde(default)]
    pub concrete_trusses: Vec<ConcreteTruss>,
    /// Slabs of [`Structure::concrete_design`], in the order it asks for.
    ///
    /// [`Structure::concrete_design`]: crate::Structure::concrete_design
    #[serde(default)]
    pub concrete_slabs: Vec<ConcreteSlab>,
    /// Footings of [`Structure::foundations`] compared with their ground, in the order given.
    ///
    /// [`Structure::foundations`]: crate::Structure::foundations
    #[serde(default)]
    pub footings: Vec<Footing>,
    /// Bars, shear, and punching of the footings of [`Structure::concrete_design`].
    ///
    /// [`Structure::concrete_design`]: crate::Structure::concrete_design
    #[serde(default)]
    pub concrete_footings: Vec<ConcreteFooting>,
    /// Straps of [`Structure::concrete_design`], in the order it asks for.
    ///
    /// [`Structure::concrete_design`]: crate::Structure::concrete_design
    #[serde(default)]
    pub concrete_straps: Vec<ConcreteStrap>,
    /// Largest deflection of each beam of [`Structure::concrete_design`] in each case.
    ///
    /// [`Structure::concrete_design`]: crate::Structure::concrete_design
    #[serde(default)]
    pub concrete_deflections: Vec<ConcreteDeflection>,
    /// Shear of the members of [`Structure::concrete_design`] with hinges at their ends.
    ///
    /// [`Structure::concrete_design`]: crate::Structure::concrete_design
    #[serde(default)]
    pub concrete_capacity_shears: Vec<ConcreteCapacityShear>,
    /// Joints of [`Structure::concrete_design`], one per direction.
    ///
    /// [`Structure::concrete_design`]: crate::Structure::concrete_design
    #[serde(default)]
    pub concrete_joints: Vec<ConcreteJoint>,
    /// Walls of `retainingWalls`, in the order given.
    #[serde(default)]
    pub retaining_walls: Vec<RetainingWall>,
    /// Walls of `retainingWalls` that floors, struts, or anchors hold, in the order given.
    #[serde(default)]
    pub propped_walls: Vec<ProppedWall>,
    /// Pieces of `connections`, or of [`Structure::connection_design`] with the actions that
    /// govern.
    ///
    /// [`Structure::connection_design`]: crate::Structure::connection_design
    #[serde(default)]
    pub connections: connections::Connections,
    /// Connections of [`Structure::connection_design`], in the order given.
    ///
    /// [`Structure::connection_design`]: crate::Structure::connection_design
    #[serde(default)]
    pub connection_design: Vec<connections::ConnectionCheck>,
    /// Masonry of [`Structure::masonry_design`]; empty without it.
    ///
    /// [`Structure::masonry_design`]: crate::Structure::masonry_design
    #[serde(default)]
    pub masonry_design: masonry::MasonryDesign,
    /// Nets of `cableNetwork`, in the order given.
    #[serde(default)]
    pub cable_networks: Vec<CableNetwork>,
    /// Lines of `powerLines`, in the order given.
    #[serde(default)]
    pub power_lines: Vec<PowerLine>,
    /// Cylindrical walls of `tanks`, in the order given.
    #[serde(default)]
    pub tank_walls: Vec<TankWall>,
    /// Rectangular tanks of `tanks`, in the order given.
    #[serde(default)]
    pub tank_cells: Vec<TankCells>,
    /// Flotation of `tanks`, in the order given.
    #[serde(default)]
    pub tank_flotation: Vec<TankFlotation>,
    /// Liquids of `tanks` in an earthquake, in the order given.
    #[serde(default)]
    pub tank_liquids: Vec<TankLiquid>,
    /// Elevated tanks of `tanks`, in the order given.
    #[serde(default)]
    pub elevated_tanks: Vec<ElevatedTank>,
    /// Beams of `compositeBeams`, in the order given.
    #[serde(default)]
    pub composite_beams: Vec<CompositeBeamResults>,
    /// Silos of `silos`, in the order given.
    #[serde(default)]
    pub silos: Vec<Silo>,
    /// Dams of `gravityDams`, in the order given.
    #[serde(default)]
    pub gravity_dams: Vec<GravityDam>,
    /// What `masonry` found.
    #[serde(default)]
    pub masonry: Option<MasonryResults>,
    /// Profiles of the steel members, in the order given.
    #[serde(default)]
    pub steel_profiles: Vec<SteelProfile>,
    /// Members of `steelMembers`, or of [`Structure::steel_design`], in the order given.
    ///
    /// [`Structure::steel_design`]: crate::Structure::steel_design
    #[serde(default)]
    pub steel_members: Vec<SteelMember>,
    /// Slopes of `slopes`, in the order given.
    #[serde(default)]
    pub slopes: Vec<Slope>,
    /// Long slopes of `slopes`, in the order given.
    #[serde(default)]
    pub infinite_slopes: Vec<InfiniteSlope>,
    /// Profiles of `liquefaction`, in the order given.
    #[serde(default)]
    pub liquefaction: Vec<LiquefactionProfile>,
    /// Walls of `sheetWalls`, in the order given.
    #[serde(default)]
    pub sheet_walls: Vec<SheetWall>,
    /// Bottoms of `sheetWalls`, in the order given.
    #[serde(default)]
    pub excavation_bottoms: Vec<ExcavationBottom>,
    /// Piping of `sheetWalls`, in the order given.
    #[serde(default)]
    pub excavation_piping: Vec<ExcavationPiping>,
    /// Anchors of `sheetWalls`, in the order given.
    #[serde(default)]
    pub anchor_lengths: Vec<AnchorLength>,
    /// Columns of `siteResponse`, in the order given.
    #[serde(default)]
    pub site_response: Vec<SiteColumn>,
    /// Spectra of `recordSpectrum`: the damping ratios of each record, in the order given.
    #[serde(default)]
    pub record_spectra: Vec<RecordSpectrum>,
    /// Tests of `soilTests`, by kinds and in the order given.
    #[serde(default)]
    pub soil_tests: Vec<SoilTest>,
    /// Grids of stone columns of `groundImprovement`, in the order given.
    #[serde(default)]
    pub stone_columns: Vec<StoneColumns>,
    /// Grids of rigid inclusions of `groundImprovement`, in the order given.
    #[serde(default)]
    pub rigid_inclusions: Vec<RigidInclusions>,
    /// Footings of `soilStructure`, in the order given.
    #[serde(default)]
    pub soil_structure: Vec<SoilStructure>,
    /// Single piles of `piles`, in the order given.
    #[serde(default)]
    pub piles: Vec<Pile>,
    /// Groups of `piles`, in the order given.
    #[serde(default)]
    pub pile_groups: Vec<PileGroup>,
    /// Tendons and columns of `stagedConstruction`, and what each stage changes.
    #[serde(default)]
    pub staged: Option<StagedResults>,
    /// What `solids` found.
    #[serde(default)]
    pub solids: Option<SolidResults>,
    #[serde(default)]
    buckling: Option<Buckling>,
    #[serde(default)]
    time_history: Option<TimeHistory>,
    #[serde(default)]
    harmonic: Option<Harmonic>,
    #[serde(default)]
    random_vibration: Option<RandomVibration>,
    #[serde(default)]
    moving_loads: Option<MovingLoads>,
    #[serde(default)]
    footfall: Option<Footfall>,
    #[serde(default)]
    pushover: Option<PushoverCurve>,
    /// Causes of the warnings.
    #[serde(rename = "diagnostics")]
    warnings: Vec<Warning>,
    #[serde(default, rename = "members")]
    identities: Vec<Identity>,
    #[serde(skip)]
    units: UnitSystem,
    #[serde(skip)]
    document: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Identity {
    id: u32,
    element: String,
    #[serde(default)]
    end_dofs: Vec<String>,
}

impl Identity {
    /// Whether an entry of the end forces is a moment.
    fn is_moment(&self, entry: usize) -> bool {
        if let Some(label) = self.end_dofs.get(entry) {
            return label.contains(".R");
        }
        if self.element.starts_with("frame2d") {
            entry % 3 == 2
        } else {
            self.element.starts_with("frame3d") && entry % 6 >= 3
        }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Warning {
    code: String,
    cause: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Buckling {
    modes: Vec<BucklingMode>,
}

/// Results of one case or combination.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CaseResults {
    /// Case name.
    pub case: String,
    /// Nodes.
    pub nodes: Vec<NodeResults>,
    /// Members and springs.
    pub members: Vec<MemberResults>,
    /// Walls and slabs.
    #[serde(default)]
    pub shells: Vec<ShellResults>,
    /// Drifts and forces by story.
    #[serde(default)]
    pub stories: Vec<StoryResults>,
    /// Struts of [`Structure::strut`](crate::Structure::strut).
    #[serde(default)]
    pub struts: Vec<StrutForce>,
    /// Forces of the strips.
    #[serde(default)]
    pub strips: Vec<StripResults>,
    /// Ground under walls and slabs, one per bed.
    #[serde(default)]
    pub ground: Vec<GroundResults>,
    /// Ground along Winkler members, one per bed of `member_beds`.
    #[serde(default)]
    pub member_ground: Vec<MemberGround>,
    /// Layered ground of [`Structure::raft`](crate::Structure::raft).
    #[serde(default)]
    pub raft: Option<RaftResults>,
}

/// Strut of two crossed diagonals.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct StrutForce {
    /// Strut ID.
    pub id: String,
    /// The diagonal that works. The other one has no force.
    pub member: u32,
    /// Its compression.
    pub force: f64,
}

/// Story of the model. The centers do not depend on the case.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Story {
    /// Story identifier.
    pub id: String,
    /// Height of its lower level.
    pub bottom: f64,
    /// Height of its upper level.
    pub top: f64,
    /// Mass along X and Y above the lower level and up to the upper one. In the plane, only X.
    /// Loads give mass only in the analyses that use it, not in the static one.
    pub mass: [f64; 2],
    /// `[x, y]`; none without mass or in the plane.
    pub center_of_mass: Option<[f64; 2]>,
    /// `[x, y]`: the point that stays in place when a torque turns the upper level. Needs
    /// one diaphragm at that level.
    pub center_of_rigidity: Option<[f64; 2]>,
    /// Centroid of what crosses the lower level, for the moments of [`StoryResults::bottom`].
    pub bottom_point: Option<[f64; 3]>,
    /// Centroid of what crosses the upper level, for the moments of [`StoryResults::top`].
    pub top_point: Option<[f64; 3]>,
    /// The groups that reach the story.
    pub groups: Vec<StoryGroup>,
}

/// Points of the moments of a group in a story.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct StoryGroup {
    /// Group identifier.
    pub id: String,
    /// Centroid at the lower level; none if the group does not cross it.
    pub bottom_point: Option<[f64; 3]>,
    /// Centroid at the upper level; none if the group does not cross it.
    pub top_point: Option<[f64; 3]>,
}

/// Forces of a strip of the model in its local axes, as those of a member.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct StripResults {
    /// Strip identifier.
    pub id: String,
    /// A cut inside the strip has two: before and after the loads and supports at its nodes.
    pub stations: Vec<Station>,
}

/// Ground of a bed of the model under its walls and slabs.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct GroundResults {
    /// Bed identifier.
    pub id: String,
    /// Force of the ground on the shells, global axes, with friction and the ground beyond
    /// their border.
    pub force: [f64; 3],
    /// The greatest pressure.
    pub max: GroundPressure,
    /// The least one; negative where the ground would have to pull.
    pub min: GroundPressure,
    /// At each node.
    pub pressures: Vec<GroundPressure>,
    /// Part of the area of the shells that presses the ground, with
    /// [`ShellBed::compression_only`](crate::ShellBed::compression_only).
    #[serde(default)]
    pub contact: Option<f64>,
}

/// Ground along the members of a bed, as one foundation beam.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MemberGround {
    /// Bed identifier.
    pub id: String,
    /// Force of the ground on the members, global axes.
    pub force: [f64; 3],
    /// Its moment about `about`, global axes.
    pub moment: [f64; 3],
    /// Middle of the members, global axes.
    pub about: [f64; 3],
    /// The greatest pressure of the stations, if the bed has a width.
    #[serde(default)]
    pub max: Option<MemberPressure>,
    /// The least one; negative where the ground would have to pull.
    #[serde(default)]
    pub min: Option<MemberPressure>,
    /// With [`MemberBed::compression_only`](crate::MemberBed::compression_only), part of the
    /// length that presses the ground.
    #[serde(default)]
    pub contact: Option<f64>,
    /// In the order of the bed.
    pub members: Vec<GroundAlong>,
}

/// Pressure of the ground at a place of a member, positive where it pushes.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct MemberPressure {
    /// The member.
    pub member: u32,
    /// From 0 to 1 along it.
    pub position: f64,
    /// Force per area.
    pub pressure: f64,
}

/// Ground along one member.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct GroundAlong {
    /// The member.
    pub id: u32,
    /// From its first node to the second.
    pub stations: Vec<GroundStation>,
}

/// Ground at a place of a member.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct GroundStation {
    /// From 0 to 1 along it.
    pub position: f64,
    /// Force of the ground on it per length, along its local y and z.
    pub load: [f64; 2],
    /// Positive where the ground pushes, if the bed has a width.
    #[serde(default)]
    pub pressure: Option<f64>,
}

/// Pressure of the ground at a node, positive where it pushes.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct GroundPressure {
    /// The node.
    pub node: u32,
    /// Force per area.
    pub pressure: f64,
}

/// Response of a story: what the part above applies on the part below at both levels, in
/// global axes, or in those of a group that has its own. Gravity is negative along the height,
/// and a lateral load keeps its sign.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct StoryResults {
    /// Story identifier.
    pub id: String,
    /// Drift along X; none without two nodes on a vertical line.
    pub drift_x: Option<DriftRange>,
    /// Drift along Y; zero in the plane.
    pub drift_y: Option<DriftRange>,
    /// `[Fx, Fy, Fz, Mx, My, Mz]` just above the lower level, about [`Story::bottom_point`].
    pub bottom: [f64; 6],
    /// `[Fx, Fy, Fz, Mx, My, Mz]` just below the upper level, about [`Story::top_point`].
    pub top: [f64; 6],
    /// The part of each group.
    pub groups: Vec<GroupResults>,
    /// Stiffness along a seismic load; only in the cases that have one, in a static analysis.
    #[serde(default)]
    pub lateral: Option<StoryStiffness>,
    /// Forces of the whole story that act together; only in a response spectrum.
    #[serde(default)]
    pub concurrent: Option<CutConcurrent>,
}

/// Axial force and moments that a wall resists together, `[Fz, Mx, My]`, or `[Fy, Mx, Mz]` in
/// the plane, about the points of [`Story`]. The rows are as in [`Station::concurrent`].
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct CutConcurrent {
    /// Just above the lower level.
    pub bottom: [[f64; 3]; 3],
    /// Just below the upper level.
    pub top: [[f64; 3]; 3],
}

/// How a story resists a seismic load along its direction. Codes limit the ratios to find
/// soft stories and buildings that twist; there are no limits here.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct StoryStiffness {
    /// Story shear over the mean of the greatest and least relative displacements of its
    /// vertical lines, force per length. None without shear or displacement.
    pub stiffness: Option<f64>,
    /// Over the stiffness of the story above.
    pub ratio_above: Option<f64>,
    /// Over the mean stiffness of the three stories above, or of those that there are.
    pub ratio_three_above: Option<f64>,
    /// Greatest drift over the mean of the greatest and the least: 1 without twist.
    pub torsion_ratio: Option<f64>,
}

/// Equivalent lateral force of a case.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SeismicForces {
    /// Case with the load.
    pub case: String,
    /// Unit direction.
    pub direction: [f64; 3],
    /// Seismic weight above the base.
    pub weight: f64,
    /// Sum of the forces.
    pub base_shear: f64,
    /// One per story, in the order of the model.
    pub stories: Vec<StoryForce>,
}

/// Part of a seismic load that a story gets.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct StoryForce {
    /// Story identifier.
    pub id: String,
    /// Weight above its lower level and up to the upper one.
    pub weight: f64,
    /// Force along the direction, shared among the nodes by their weight.
    pub force: f64,
    /// Accidental torsion about Z.
    pub torsion: f64,
    /// What multiplied the torsion, already in it; only if the load asks for it.
    #[serde(default)]
    pub amplification: Option<f64>,
    /// `[x, y]` of the weight, where the force acts; none without weight or in the plane.
    pub center: Option<[f64; 2]>,
}

/// Accidental torsion of a floor in a spectrum, already in the values of its [`Envelope`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct StoryTorsion {
    /// Story identifier.
    pub id: String,
    /// What the floor adds to the greatest shear of the story above, along the direction.
    pub force: f64,
    /// Moment about Z, to either side.
    pub torsion: f64,
    /// What multiplied the torsion; 1 without amplification.
    pub amplification: f64,
}

/// Forces of a group in a story, as in [`StoryResults`] but about its own points.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct GroupResults {
    /// Group identifier.
    pub id: String,
    /// `[Fx, Fy, Fz, Mx, My, Mz]` just above the lower level.
    pub bottom: [f64; 6],
    /// `[Fx, Fy, Fz, Mx, My, Mz]` just below the upper level.
    pub top: [f64; 6],
    /// Forces that act together; only in a response spectrum.
    #[serde(default)]
    pub concurrent: Option<CutConcurrent>,
}

/// Drifts among the vertical lines of a story: relative displacement over its height.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct DriftRange {
    /// Greatest drift.
    pub max: Drift,
    /// Least drift.
    pub min: Drift,
}

/// Drift of a vertical line.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Drift {
    /// Relative displacement over height, without units.
    pub value: f64,
    /// Node of the line at the upper level.
    pub node: u32,
}

impl DriftRange {
    /// The drift of greatest magnitude.
    pub fn peak(&self) -> Drift {
        if self.max.value.abs() >= self.min.value.abs() {
            self.max
        } else {
            self.min
        }
    }
}

impl StoryResults {
    /// Finds a group that reaches the story.
    pub fn group(&self, id: &str) -> Option<&GroupResults> {
        self.groups.iter().find(|g| g.id == id)
    }
}

/// Results of a combination.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CombinationResults {
    /// Combination identifier.
    pub id: String,
    /// Its values.
    pub results: CaseResults,
}

/// Global displacements and reactions of a node.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct NodeResults {
    /// Node identifier.
    pub id: u32,
    /// `[Ux, Uy, Uz, Rx, Ry, Rz]`: length and rad.
    pub displacements: [f64; 6],
    /// `[Fx, Fy, Fz, Mx, My, Mz]`: force and moment.
    pub reactions: [f64; 6],
}

impl NodeResults {
    /// Displacement along X.
    pub fn ux(&self) -> f64 {
        self.displacements[0]
    }
    /// Displacement along Y.
    pub fn uy(&self) -> f64 {
        self.displacements[1]
    }
    /// Displacement along Z.
    pub fn uz(&self) -> f64 {
        self.displacements[2]
    }
    /// Rotation about X, rad.
    pub fn rx(&self) -> f64 {
        self.displacements[3]
    }
    /// Rotation about Y, rad.
    pub fn ry(&self) -> f64 {
        self.displacements[4]
    }
    /// Rotation about Z, rad.
    pub fn rz(&self) -> f64 {
        self.displacements[5]
    }
}

/// Internal force of a member, in its local axes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum Force {
    /// Axial force, positive in tension.
    N,
    /// Shear along local y.
    Vy,
    /// Shear along local z.
    Vz,
    /// Torsion.
    T,
    /// Moment about local y.
    My,
    /// Moment about local z.
    Mz,
}

/// Internal forces of a member or spring.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MemberResults {
    /// Member identifier.
    pub id: u32,
    /// Actions on both ends in local axes, by node and DOF of the element.
    #[serde(rename = "end_forces_local")]
    pub end_forces: Vec<f64>,
    /// Sections along the member.
    pub stations: Vec<Station>,
    /// The seven computed sections of a fiber member; empty in the others.
    #[serde(default)]
    pub sections: Vec<FiberState>,
    /// Its plastic hinges, from the first end; empty without them.
    #[serde(default)]
    pub hinges: Vec<HingeState>,
    /// Its state if it is an isolator.
    #[serde(default)]
    pub isolator: Option<IsolatorState>,
    extremes: Vec<Extremes>,
}

/// State of an isolator.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct IsolatorState {
    /// Horizontal displacement of the upper end from the axis of the isolator, along X and Y.
    pub displacement: [f64; 2],
    /// Horizontal force along X and Y.
    pub force: [f64; 2],
    /// Axial force, positive in tension.
    pub axial_force: f64,
    /// Vertical elongation; positive where a pendulum has lifted.
    pub elongation: f64,
}

/// State of a plastic hinge at one end of a member.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct HingeState {
    /// x/L from the first node: 0 or 1.
    pub position: f64,
    /// Plastic rotation about local `[y, z]`, rad.
    pub plastic_rotation: [f64; 2],
    /// Rotation consumed from its curves, rad.
    pub traveled: f64,
    /// Axial force, positive in tension.
    pub axial_force: f64,
    /// Moment about local `[y, z]`, with the signs of the stations.
    pub moment: [f64; 2],
    /// Moments over what it resists now with its axial force: 1 while it turns.
    pub usage: f64,
}

/// State of a computed section of a fiber member.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FiberState {
    /// x/L from the first node.
    pub position: f64,
    /// Strain at the member axis, positive in tension.
    pub axial_strain: f64,
    /// Curvature about local z, 1/length.
    pub curvature: f64,
    /// Axial force that the fibers resist.
    pub axial_force: f64,
    /// Moment about local z that the fibers resist.
    pub moment: f64,
    /// Curvature about local y, 1/length; only in space.
    #[serde(default)]
    pub curvature_y: Option<f64>,
    /// Moment about local y that the fibers resist; only in space.
    #[serde(default)]
    pub moment_y: Option<f64>,
    /// Least and greatest strain of each material.
    pub strains: Vec<StrainRange>,
}

/// Least and greatest strain among the fibers of a material, positive in tension.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct StrainRange {
    /// Name of the material.
    #[serde(rename = "law")]
    pub material: String,
    /// Least strain.
    pub min: f64,
    /// Greatest strain.
    pub max: f64,
    /// Least strain on the law as it was written, only with [`Structure::law_strains`]: what
    /// goes past the peak of a concrete is given for its `crushing_length`, to compare it with
    /// the strain that crushes it.
    ///
    /// [`Structure::law_strains`]: crate::Structure::law_strains
    #[serde(default)]
    pub law_min: Option<f64>,
    /// Greatest strain on that law.
    #[serde(default)]
    pub law_max: Option<f64>,
}

/// Internal forces at one section.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Station {
    /// x/L from the first node.
    pub position: f64,
    /// `[N, Vy, Vz, T, My, Mz]`.
    #[serde(rename = "forces_local")]
    pub forces: [f64; 6],
    /// Only in a response spectrum: the row `i` has `[N, My, Mz]` when the `i`-th of them has
    /// its value in `forces`. In an [`Envelope`] the signs of a row can only change all
    /// together; in a [`SeismicCombination`] they are final.
    #[serde(default)]
    pub concurrent: Option<[[f64; 3]; 3]>,
}

/// Tendon of the stages that works as steel of a section.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SectionTendon {
    /// Tendon ID.
    pub id: String,
    /// Place in the section, local y and z.
    pub at: [f64; 2],
    /// Stress that it would have if the section had no strain.
    pub stress: f64,
}

/// A reinforced concrete section compared with every station of a member. Each value comes
/// from the place where it is largest; what the design did not ask for is `None`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ConcreteMember {
    /// Member ID.
    pub member: u32,
    /// Section ID.
    pub section: String,
    /// Part of the length compared, x/L; `None` is all of it.
    #[serde(default)]
    pub range: Option<[f64; 2]>,
    /// Axial force and moments.
    #[serde(default)]
    pub strength: Option<ConcreteBending>,
    /// Stirrups, with shear and torsion together.
    #[serde(default)]
    pub stirrups: Option<ConcreteShear>,
    /// Concrete struts, with shear and torsion together.
    #[serde(default)]
    pub struts: Option<ConcreteShear>,
    /// Shear and torsion that the section resists without stirrups.
    #[serde(default)]
    pub plain: Option<ConcreteShear>,
    /// Shear and torsion that nothing in the section resists, so they are not checked.
    #[serde(default)]
    pub unresisted: Option<Unresisted>,
    /// Compression of the concrete under service loads.
    #[serde(default)]
    pub concrete_stress: Option<ServiceStress>,
    /// Tension of the bars under service loads.
    #[serde(default)]
    pub steel_stress: Option<ServiceStress>,
    /// Wall of its profiles nearest to its local buckling under service loads.
    #[serde(default)]
    pub wall_stress: Option<ServiceWall>,
    /// Tension of its tendons under service loads.
    #[serde(default)]
    pub tendon_stress: Option<ServiceStress>,
    /// Widest crack.
    #[serde(default)]
    pub crack_width: Option<ServiceCrack>,
    /// Bars and stirrups taken, when the section has options.
    #[serde(default)]
    pub chosen: Option<ChosenOptions>,
    /// Every place compared with `strength`, if the check asks for `stations`.
    #[serde(default)]
    pub stations: Vec<ConcreteStation>,
}

/// A reinforced concrete section compared with every station of a strip, as in
/// [`ConcreteMember`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ConcreteStrip {
    /// Strip ID.
    pub strip: String,
    /// Truss whose section this is: the forces leave out the shear and moment that it takes.
    #[serde(default)]
    pub truss: Option<String>,
    /// Section ID.
    pub section: String,
    /// Part of the length compared, x/L; `None` is all of it.
    #[serde(default)]
    pub range: Option<[f64; 2]>,
    /// Axial force and moments.
    #[serde(default)]
    pub strength: Option<ConcreteBending>,
    /// Stirrups, with shear and torsion together.
    #[serde(default)]
    pub stirrups: Option<ConcreteShear>,
    /// Concrete struts, with shear and torsion together.
    #[serde(default)]
    pub struts: Option<ConcreteShear>,
    /// Shear and torsion that the section resists without stirrups.
    #[serde(default)]
    pub plain: Option<ConcreteShear>,
    /// Shear and torsion that nothing in the section resists, so they are not checked.
    #[serde(default)]
    pub unresisted: Option<Unresisted>,
    /// Compression of the concrete under service loads.
    #[serde(default)]
    pub concrete_stress: Option<ServiceStress>,
    /// Tension of the bars under service loads.
    #[serde(default)]
    pub steel_stress: Option<ServiceStress>,
    /// Wall of its profiles nearest to its local buckling under service loads.
    #[serde(default)]
    pub wall_stress: Option<ServiceWall>,
    /// Tension of its tendons under service loads.
    #[serde(default)]
    pub tendon_stress: Option<ServiceStress>,
    /// Widest crack.
    #[serde(default)]
    pub crack_width: Option<ServiceCrack>,
    /// Bars and stirrups taken, when the section has options.
    #[serde(default)]
    pub chosen: Option<ChosenOptions>,
    /// Every place compared with `strength`, if the check asks for `stations`.
    #[serde(default)]
    pub stations: Vec<ConcreteStation>,
}

/// A reinforced concrete section compared with the forces of a strap and its two footings. In
/// every place, `position` is 0 at the outer end of the first footing and 1 at that of the
/// second.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ConcreteStrap {
    /// Strap ID.
    pub strap: String,
    /// Section ID; empty if the strap only asks for diagrams.
    #[serde(default)]
    pub section: String,
    /// Axial force and moments.
    #[serde(default)]
    pub strength: Option<ConcreteBending>,
    /// Stirrups, with shear and torsion together.
    #[serde(default)]
    pub stirrups: Option<ConcreteShear>,
    /// Concrete struts, with shear and torsion together.
    #[serde(default)]
    pub struts: Option<ConcreteShear>,
    /// Shear and torsion that the section resists without stirrups.
    #[serde(default)]
    pub plain: Option<ConcreteShear>,
    /// Shear and torsion that nothing in the section resists, so they are not checked.
    #[serde(default)]
    pub unresisted: Option<Unresisted>,
    /// Compression of the concrete under service loads.
    #[serde(default)]
    pub concrete_stress: Option<ServiceStress>,
    /// Tension of the bars under service loads.
    #[serde(default)]
    pub steel_stress: Option<ServiceStress>,
    /// Wall of its profiles nearest to its local buckling under service loads.
    #[serde(default)]
    pub wall_stress: Option<ServiceWall>,
    /// Widest crack.
    #[serde(default)]
    pub crack_width: Option<ServiceCrack>,
    /// Bars and stirrups taken, when the section has options.
    #[serde(default)]
    pub chosen: Option<ChosenOptions>,
    /// Each case apart, if the strap asks for `results_by_case`.
    #[serde(default)]
    pub cases: Vec<ConcreteStrapCase>,
    /// Moment and shear of each case, if it asks for `stations`.
    #[serde(default)]
    pub force_diagrams: Vec<StrapDiagram>,
    /// Cases where a footing lifts or tips, which are not compared.
    #[serde(default)]
    pub unstable: Vec<String>,
}

/// A [`ConcreteStrap`] in one case, with the bars that all of them take.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ConcreteStrapCase {
    /// Case or combination.
    pub from: String,
    /// Whether the ground balances all the footings joined to it. If it does not, the rest is
    /// not complete.
    pub stable: bool,
    /// Axial force and moments.
    #[serde(default)]
    pub strength: Option<ConcreteBending>,
    /// Stirrups, with shear and torsion together.
    #[serde(default)]
    pub stirrups: Option<ConcreteShear>,
    /// Concrete struts, with shear and torsion together.
    #[serde(default)]
    pub struts: Option<ConcreteShear>,
    /// Shear and torsion that the section resists without stirrups.
    #[serde(default)]
    pub plain: Option<ConcreteShear>,
    /// Shear and torsion that nothing in the section resists, so they are not checked.
    #[serde(default)]
    pub unresisted: Option<Unresisted>,
    /// Compression of the concrete under service loads.
    #[serde(default)]
    pub concrete_stress: Option<ServiceStress>,
    /// Tension of the bars under service loads.
    #[serde(default)]
    pub steel_stress: Option<ServiceStress>,
    /// Wall of its profiles nearest to its local buckling under service loads.
    #[serde(default)]
    pub wall_stress: Option<ServiceWall>,
    /// Widest crack.
    #[serde(default)]
    pub crack_width: Option<ServiceCrack>,
}

/// Moment and shear along a [`ConcreteStrap`] in one case.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct StrapDiagram {
    /// Case or combination.
    pub from: String,
    /// From end to end.
    pub stations: Vec<StrapStation>,
}

/// Section of a [`StrapDiagram`], with the footing under it if there is one. Each value is the
/// least and the largest one, equal unless the forces of the case do not act together.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct StrapStation {
    /// 0 at the outer end of the first footing and 1 at that of the second.
    pub position: f64,
    /// From the center of the first footing toward the second.
    pub at: f64,
    /// `before` or `after`, where the forces jump: at the center of a column, or of a footing
    /// with another strap.
    #[serde(default)]
    pub beside: Option<String>,
    /// Positive when it stretches the bottom.
    pub moment: [f64; 2],
    /// Positive when what is before the section is pushed up.
    pub shear: [f64; 2],
}

/// A reinforced concrete section compared with the forces of a wall in one story. In every
/// place, `position` is 0 at the lower level and 1 at the upper one.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ConcreteWall {
    /// Group that is the wall.
    pub group: String,
    /// Story ID.
    pub story: String,
    /// Section ID.
    pub section: String,
    /// Axial force and moments.
    #[serde(default)]
    pub strength: Option<ConcreteBending>,
    /// Stirrups, with shear and torsion together.
    #[serde(default)]
    pub stirrups: Option<ConcreteShear>,
    /// Concrete struts, with shear and torsion together.
    #[serde(default)]
    pub struts: Option<ConcreteShear>,
    /// Shear and torsion that the section resists without stirrups.
    #[serde(default)]
    pub plain: Option<ConcreteShear>,
    /// Shear and torsion that nothing in the section resists, so they are not checked.
    #[serde(default)]
    pub unresisted: Option<Unresisted>,
    /// Compression of the concrete under service loads.
    #[serde(default)]
    pub concrete_stress: Option<ServiceStress>,
    /// Tension of the bars under service loads.
    #[serde(default)]
    pub steel_stress: Option<ServiceStress>,
    /// Wall of its profiles nearest to its local buckling under service loads.
    #[serde(default)]
    pub wall_stress: Option<ServiceWall>,
    /// Widest crack.
    #[serde(default)]
    pub crack_width: Option<ServiceCrack>,
    /// Bars and stirrups taken, when the section has options.
    #[serde(default)]
    pub chosen: Option<ChosenOptions>,
    /// Largest compression of the gross section if it stayed elastic.
    #[serde(default)]
    pub gross_compression: Option<ServiceStress>,
    /// Compressed zone in each direction of sway and back.
    #[serde(default)]
    pub sway: Vec<WallSway>,
}

/// Shells of a slab with the moments that their bars need, per width.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ConcreteSlab {
    /// Slab ID.
    pub slab: String,
    /// Largest moment for the bars of each face and direction that need it.
    pub required: Vec<SlabMoment>,
    /// Largest use of the bars of its sections, where they are; `None` without sections.
    #[serde(default)]
    pub strength: Option<SlabUse>,
    /// Largest tension that the forces in its plane give to the bars of a direction; the
    /// comparison counts it.
    #[serde(default)]
    pub tension: Option<SlabTension>,
    /// Largest shear, away from the columns.
    #[serde(default)]
    pub shear: Option<SlabShear>,
    /// Shear around each of its columns, one for each perimeter.
    #[serde(default)]
    pub punching: Vec<SlabPunching>,
    /// Largest compression of the concrete in service.
    #[serde(default)]
    pub concrete_stress: Option<SlabStress>,
    /// Largest tension of the bars in service.
    #[serde(default)]
    pub steel_stress: Option<SlabStress>,
    /// Widest crack in service, at the bars or at the face.
    #[serde(default)]
    pub crack_width: Option<SlabCrack>,
    /// Options that its sections took.
    #[serde(default)]
    pub chosen: SlabOptions,
    /// Deflections of its states, and then of its sums.
    #[serde(default)]
    pub deflections: Vec<SlabDeflection>,
}

/// Deflection of a [`ConcreteSlab`] with its cracks, in a state or in a sum of states. All are
/// positive away from the top face.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SlabDeflection {
    /// State or sum.
    pub id: String,
    /// Node with the largest deflection.
    pub node: u32,
    /// The largest one, from where the model has its nodes.
    pub deflection: f64,
    /// That of every node of the slab, and of those that crack with it.
    pub nodes: Vec<SlabNodeDeflection>,
    /// The largest one from each line that the input asks for.
    #[serde(default)]
    pub chords: Vec<SlabChord>,
    /// Case or combination of a state.
    #[serde(default)]
    pub load: Option<String>,
    /// Largest share of the cracked state, 0 to 1, of a state.
    #[serde(default)]
    pub cracked: Option<f64>,
    /// Times that a state solved the structure.
    #[serde(default)]
    pub iterations: Option<u32>,
    /// Share of the cracked state in each shell of a state.
    #[serde(default)]
    pub shells: Vec<SlabCracking>,
    /// Largest share of the cracked state along each member that cracks too.
    #[serde(default)]
    pub members: Vec<SlabMemberCracking>,
}

/// Member that cracks with a slab, in a [`SlabDeflection`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SlabMemberCracking {
    /// Member ID.
    pub id: u32,
    /// Share of the cracked state, 0 to 1.
    pub cracked: f64,
}

/// Node of a [`SlabDeflection`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SlabNodeDeflection {
    /// Node ID.
    pub id: u32,
    /// Its deflection.
    pub deflection: f64,
}

/// Deflection of a slab from the straight line between two of its nodes.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SlabChord {
    /// Line ID.
    pub id: String,
    /// Between both nodes.
    pub length: f64,
    /// Node with the largest deflection.
    pub node: u32,
    /// Its distance from the first node.
    pub position: f64,
    /// The largest one.
    pub deflection: f64,
}

/// Cracks of a shell of a slab.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SlabCracking {
    /// Shell ID.
    pub id: u32,
    /// Share of the cracked state for the bars along and across, 0 to 1.
    pub cracked: [f64; 2],
}

/// Moment that the bars of a face of a [`ConcreteSlab`] need with torsion, with the least steel.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SlabMoment {
    /// `bottom` or `top`.
    pub face: String,
    /// `along` or `across`: that of the bars.
    pub direction: String,
    /// Moment per width across the bars.
    pub moment: f64,
    /// Tension of the same bars, per width.
    #[serde(default)]
    pub tension: f64,
    /// What the section of that direction resists with that tension.
    #[serde(default)]
    pub resisted: Option<f64>,
    /// Case or combination.
    pub from: String,
    /// Shell ID.
    pub shell: u32,
    /// Natural coordinates in the shell.
    pub position: [f64; 2],
    /// Column whose band shares the forces.
    #[serde(default)]
    pub column: Option<String>,
}

/// Moments of a [`ConcreteSlab`] where its bars are closest to their strength.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SlabUse {
    /// Demand over strength in the worst direction: up to 1 the bars resist.
    pub utilization: f64,
    /// `[along, across, torsion]` per width, in the axes of the bars `along`; positive ones
    /// stretch the bottom face.
    pub moments: [f64; 3],
    /// Tension of the bars `along` and of the others, per width.
    #[serde(default)]
    pub tension: [f64; 2],
    /// `along` or `across` over a column, where each direction is compared alone.
    #[serde(default)]
    pub direction: Option<String>,
    /// Case or combination.
    pub from: String,
    /// Shell ID.
    pub shell: u32,
    /// Natural coordinates in the shell.
    pub position: [f64; 2],
    /// Column whose band shares the forces.
    #[serde(default)]
    pub column: Option<String>,
}

/// Tension of the bars of a [`ConcreteSlab`] by the forces in its plane.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SlabTension {
    /// Per width across the bars.
    pub force: f64,
    /// Case or combination.
    pub from: String,
    /// Shell ID.
    pub shell: u32,
    /// Natural coordinates in the shell.
    pub position: [f64; 2],
    /// Column whose band shares the forces.
    #[serde(default)]
    pub column: Option<String>,
}

/// Shear of a [`ConcreteSlab`] where it is closest to its strength, or where it is largest if
/// its sections give none.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SlabShear {
    /// In the direction with most, per width.
    pub force: f64,
    /// `along` or `across`: the bars whose ribs take it. `None` in a solid slab.
    #[serde(default)]
    pub direction: Option<String>,
    /// Demand over strength: up to 1 it resists.
    #[serde(default)]
    pub utilization: Option<f64>,
    /// Case or combination.
    pub from: String,
    /// Shell ID.
    pub shell: u32,
    /// Natural coordinates in the shell.
    pub position: [f64; 2],
}

/// Shear of a [`ConcreteSlab`] on a perimeter around a column, in the case that loads it most.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SlabPunching {
    /// Column ID.
    pub column: String,
    /// From the faces of the column to the perimeter.
    pub distance: f64,
    /// Of the perimeter, without what free edges and openings take.
    pub length: f64,
    /// Case or combination.
    pub from: String,
    /// Force that the column gives the slab, positive toward its top face.
    pub shear: f64,
    /// About the first bars and about the normal to them at the node, by the right-hand rule.
    pub moments: [f64; 2],
    /// Largest stress, in magnitude.
    pub stress: f64,
    /// Where it is, from the node: along the first bars and normal to them.
    pub point: [f64; 2],
    /// Stress that the concrete and its reinforcement resist.
    pub resisted: f64,
    /// Demand over strength: up to 1 it resists.
    pub utilization: f64,
    /// All the points of a nonlinear analysis, and not only the cases that the design names.
    #[serde(default)]
    pub path: Option<PunchingPath>,
}

/// Punching along a pushover, a nonlinear history, or the steps of a nonlinear static analysis.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PunchingPath {
    /// Point with the greatest utilization.
    pub worst: PunchingPoint,
    /// First point beyond the resistance, if there is any. The analysis keeps the connection,
    /// so its results from there on are not valid.
    #[serde(default)]
    pub first_exceeded: Option<PunchingPoint>,
}

/// Punching at one point of a nonlinear analysis, with the forces that act together there.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PunchingPoint {
    /// As in [`SlabPunching`].
    pub shear: f64,
    /// As in [`SlabPunching`].
    pub moments: [f64; 2],
    /// Largest stress, in magnitude.
    pub stress: f64,
    /// Where it is, as in [`SlabPunching`].
    pub point: [f64; 2],
    /// Demand over strength: up to 1 it resists.
    pub utilization: f64,
    /// Of the control of a pushover, length or rad.
    #[serde(default)]
    pub displacement: Option<f64>,
    /// Factor of the lateral pattern, or of the case of a nonlinear static analysis.
    #[serde(default)]
    pub load_factor: Option<f64>,
    /// Instant of a history, s.
    #[serde(default)]
    pub time: Option<f64>,
    /// Mode of a modal combination, from 1.
    #[serde(default)]
    pub mode: Option<usize>,
    /// Displacement, time, or load factor of the point before the first excess, which is
    /// between both.
    #[serde(default)]
    pub previous: Option<f64>,
}

/// Stress of a section of a [`ConcreteSlab`] in service.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SlabStress {
    /// Stress.
    pub stress: f64,
    /// Moment and tension that cause it.
    #[serde(flatten)]
    pub at: SlabService,
}

/// Crack of a [`ConcreteSlab`] in service.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SlabCrack {
    /// Width.
    pub width: f64,
    /// Moment and tension that cause it.
    #[serde(flatten)]
    pub at: SlabService,
}

/// What bends a section of a [`ConcreteSlab`] in service, and where.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SlabService {
    /// `bottom` or `top`: the face that it stretches.
    pub face: String,
    /// `along` or `across`: that of the bars.
    pub direction: String,
    /// Moment with the torsion, per width.
    pub moment: f64,
    /// Tension of the same bars, per width.
    #[serde(default)]
    pub tension: f64,
    /// Case or combination.
    pub from: String,
    /// Shell ID.
    pub shell: u32,
    /// Natural coordinates in the shell.
    pub position: [f64; 2],
    /// Column whose band shares the forces.
    #[serde(default)]
    pub column: Option<String>,
}

/// Options of the sections of a [`ConcreteSlab`], for those that have them.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct SlabOptions {
    /// Of the bars along the first direction.
    #[serde(default)]
    pub along: Option<ChosenOptions>,
    /// Of the others.
    #[serde(default)]
    pub across: Option<ChosenOptions>,
}

/// A footing compared with its ground, each value in the case where it is worst.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Footing {
    /// Footing ID.
    pub footing: String,
    /// Largest contact pressure.
    #[serde(default)]
    pub pressure: Option<FootingPressure>,
    /// Smallest part of the base in contact.
    #[serde(default)]
    pub contact: Option<FootingContact>,
    /// About the edge where it is closest to tip, as moments.
    #[serde(default)]
    pub overturning: Option<FootingCheck>,
    /// Horizontal force.
    #[serde(default)]
    pub sliding: Option<FootingCheck>,
    /// Water and tension of the column against the weight.
    #[serde(default)]
    pub uplift: Option<FootingCheck>,
    /// Vertical force against each method asked for.
    #[serde(default)]
    pub bearing: Vec<FootingBearing>,
    /// Largest settlement at its center, with that of the others.
    #[serde(default)]
    pub settlement: Option<FootingSettlement>,
    /// Largest slope toward another footing in the same case.
    #[serde(default)]
    pub distortion: Option<FootingDistortion>,
    /// Pull of the column against each method asked for.
    #[serde(default)]
    pub pullout: Vec<FootingPullout>,
    /// Springs of the ground, to put in the model.
    #[serde(default)]
    pub springs: Option<FootingSprings>,
    /// One for each case of the settlement.
    #[serde(default)]
    pub flexibility: Vec<FootingFlexibility>,
    /// Each case apart, if the footing asks for `results_by_case`.
    #[serde(default)]
    pub cases: Vec<FootingCase>,
    /// Cases that something in the ground cannot balance: they have no utilization there.
    #[serde(default)]
    pub unstable: Vec<String>,
}

/// A [`Footing`] in one case. Places are from its node, along its sides.
///
/// When the forces of the case do not act together, each check has the worst combination of
/// their extremes, and the load and the contact are those with the largest pressure.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FootingCase {
    /// Case or combination.
    pub from: String,
    /// Whether the ground balances it in every check; `None` in a case of settlement only.
    #[serde(default)]
    pub stable: Option<bool>,
    /// Whole vertical load on the ground, positive downward.
    #[serde(default)]
    pub vertical: Option<f64>,
    /// Horizontal load along the sides of the footing.
    #[serde(default)]
    pub horizontal: Option<[f64; 2]>,
    /// Where the load crosses the base.
    #[serde(default)]
    pub resultant: Option<[f64; 2]>,
    /// `[a, b, c]`: the pressure at `x`, `y` is `max(0, a + b·x + c·y)`.
    #[serde(default)]
    pub plane: Option<[f64; 3]>,
    /// Pressure at the corners of the base.
    #[serde(default)]
    pub corners: Vec<FootingCorner>,
    /// Corners of the part of the base that touches the ground.
    #[serde(default)]
    pub contact_polygon: Vec<[f64; 2]>,
    /// Overturning about each edge.
    #[serde(default)]
    pub edges: Vec<FootingEdge>,
    /// As in [`Footing`].
    #[serde(default)]
    pub pressure: Option<FootingPressure>,
    /// As in [`Footing`].
    #[serde(default)]
    pub contact: Option<FootingContact>,
    /// As in [`Footing`].
    #[serde(default)]
    pub overturning: Option<FootingCheck>,
    /// As in [`Footing`].
    #[serde(default)]
    pub sliding: Option<FootingCheck>,
    /// As in [`Footing`].
    #[serde(default)]
    pub uplift: Option<FootingCheck>,
    /// As in [`Footing`].
    #[serde(default)]
    pub bearing: Vec<FootingBearing>,
    /// In a case of settlement.
    #[serde(default)]
    pub settlement: Option<FootingSettlement>,
    /// The steepest one in a case of settlement.
    #[serde(default)]
    pub distortion: Option<FootingDistortion>,
}

/// Contact pressure at a corner of a [`Footing`].
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct FootingCorner {
    /// Corner.
    pub point: [f64; 2],
    /// Pressure.
    pub pressure: f64,
}

/// Overturning of a [`Footing`] about one edge.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FootingEdge {
    /// Side of the footing that the edge follows: `along` or `across`.
    pub axis: String,
    /// Its ends.
    pub edge: [[f64; 2]; 2],
    /// Moment that tips it.
    pub demand: f64,
    /// Moment that holds it, with its resistance factor.
    pub resisted: f64,
    /// Up to 1 it resists; `None` if nothing holds it.
    #[serde(default)]
    pub utilization: Option<f64>,
}

/// The column of a [`Footing`] pulls against the ground over it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FootingPullout {
    /// `cone`, `vertical_shear`, or `bearing_above`.
    pub method: String,
    /// Case or combination.
    pub from: String,
    /// Pull.
    pub demand: f64,
    /// What it resists, with its factor.
    pub resisted: f64,
    /// Up to 1 it resists.
    pub utilization: f64,
}

/// Springs of the ground under a [`Footing`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FootingSprings {
    /// Center of the base.
    pub at: [f64; 3],
    /// One for each DOF.
    pub springs: Vec<FootingSpring>,
}

/// One of [`FootingSprings`], for [`Structure::spring`](crate::Structure::spring) if it has no
/// `rotation`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FootingSpring {
    /// In the axes of the model, or in those of `rotation`.
    #[serde(deserialize_with = "dof")]
    pub dof: Dof,
    /// Force per length, or moment per rad.
    pub k: f64,
    /// Axes of the footing, if they are not those of the model.
    #[serde(default)]
    pub rotation: Option<[[f64; 3]; 3]>,
}

fn dof<'de, D: serde::Deserializer<'de>>(value: D) -> Result<Dof, D::Error> {
    Ok(crate::input::Component::deserialize(value)?.dof())
}

/// How much more a [`Footing`] settles around the state of a case.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FootingFlexibility {
    /// Case or combination.
    pub from: String,
    /// Length per vertical force on each of the footings, in their order.
    pub settlements: Vec<f64>,
}

/// Largest pressure under a [`Footing`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FootingPressure {
    /// Case or combination.
    pub from: String,
    /// Pressure.
    pub pressure: f64,
    /// Where it is, from the node, along the sides of the footing.
    pub point: [f64; 2],
    /// Over the `pressure` of its soil: up to 1 it resists.
    #[serde(default)]
    pub utilization: Option<f64>,
}

/// Contact of a [`Footing`] with the ground.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FootingContact {
    /// Case or combination.
    pub from: String,
    /// Part of its area, 1 when it is whole.
    pub fraction: f64,
}

/// What tips, moves, or lifts a [`Footing`] against what holds it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FootingCheck {
    /// Case or combination.
    pub from: String,
    /// Force, or moment for overturning.
    pub demand: f64,
    /// With its resistance factor.
    pub resisted: f64,
    /// Demand over strength: up to 1 it resists.
    pub utilization: f64,
}

/// Bearing capacity of the ground under a [`Footing`] with one method.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FootingBearing {
    /// `terzaghi`, `meyerhof`, `hansen`, or `vesic`.
    pub method: String,
    /// Case or combination.
    pub from: String,
    /// Ultimate pressure on the effective area.
    pub pressure: f64,
    /// Effective area, centered on the load.
    pub area: f64,
    /// Vertical force at the base.
    pub demand: f64,
    /// Pressure times area, with its resistance factor.
    pub resisted: f64,
    /// Demand over strength: up to 1 it resists.
    pub utilization: f64,
}

/// Settlement of the center of a [`Footing`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FootingSettlement {
    /// Case or combination.
    pub from: String,
    /// Mean pressure above what the ground already carried.
    pub pressure: f64,
    /// Elastic part.
    pub immediate: f64,
    /// Final primary consolidation.
    pub consolidation: f64,
    /// Sum of both.
    pub total: f64,
}

/// Difference of settlement between a [`Footing`] and another one.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FootingDistortion {
    /// Case or combination.
    pub from: String,
    /// ID of the other footing.
    pub other: String,
    /// Settlement of this one minus that of the other.
    pub settlement: f64,
    /// Between their centers.
    pub distance: f64,
    /// Difference over distance.
    pub slope: f64,
}

/// Concrete of a footing, each value in the case where it is worst.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ConcreteFooting {
    /// Footing ID.
    pub footing: String,
    /// Largest moment at the faces of the column for the bars of each direction and face.
    pub bending: Vec<FootingBending>,
    /// Largest shear of each direction.
    pub shear: Vec<FootingShear>,
    /// One for each perimeter that lies on the footing.
    #[serde(default)]
    pub punching: Vec<FootingPunching>,
    /// Largest compression of the concrete in service.
    #[serde(default)]
    pub concrete_stress: Option<FootingStress>,
    /// Largest tension of the bars in service.
    #[serde(default)]
    pub steel_stress: Option<FootingStress>,
    /// Widest crack in service.
    #[serde(default)]
    pub crack_width: Option<FootingCrack>,
    /// Options that its sections took.
    #[serde(default)]
    pub chosen: SlabOptions,
    /// Each case apart, if the footing asks for `results_by_case`.
    #[serde(default)]
    pub cases: Vec<ConcreteFootingCase>,
    /// Sections asked for in `cuts`.
    #[serde(default)]
    pub cuts: Vec<FootingCut>,
    /// Along both sides in each case, if it asks for `stations`.
    #[serde(default)]
    pub force_diagrams: Vec<FootingDiagram>,
    /// Cases without equilibrium with the ground, which are not compared.
    #[serde(default)]
    pub unstable: Vec<String>,
}

/// A [`ConcreteFooting`] in one case, with the bars that all of them take.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ConcreteFootingCase {
    /// Case or combination.
    pub from: String,
    /// Whether the ground balances it. The rest is empty if it does not.
    pub stable: bool,
    /// See [`ConcreteFooting::bending`].
    pub bending: Vec<FootingBending>,
    /// See [`ConcreteFooting::shear`].
    pub shear: Vec<FootingShear>,
    /// See [`ConcreteFooting::punching`].
    #[serde(default)]
    pub punching: Vec<FootingPunching>,
    /// See [`ConcreteFooting::concrete_stress`].
    #[serde(default)]
    pub concrete_stress: Option<FootingStress>,
    /// See [`ConcreteFooting::steel_stress`].
    #[serde(default)]
    pub steel_stress: Option<FootingStress>,
    /// See [`ConcreteFooting::crack_width`].
    #[serde(default)]
    pub crack_width: Option<FootingCrack>,
}

/// Section of a [`ConcreteFooting`] in each case that the ground balances.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FootingCut {
    /// `along` or `across`: that of the bars that cross it.
    pub direction: String,
    /// Column whose part of the load it has, across the row of a combined footing.
    #[serde(default)]
    pub node: Option<u32>,
    /// From the first node, along that side.
    pub at: f64,
    /// One for each case.
    pub cases: Vec<FootingCutForces>,
}

/// Forces of a [`FootingCut`] in one case, per width: the least and the largest value, equal
/// unless the forces of the case do not act together or the section has a jump.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FootingCutForces {
    /// Case or combination.
    pub from: String,
    /// Positive when it stretches the bottom.
    pub moment: [f64; 2],
    /// Positive when what is before the section is pushed up.
    pub shear: [f64; 2],
}

/// Forces along one side of a [`ConcreteFooting`] in one case.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FootingDiagram {
    /// As in [`FootingCut`].
    pub direction: String,
    /// As in [`FootingCut`].
    #[serde(default)]
    pub node: Option<u32>,
    /// Case or combination.
    pub from: String,
    /// From end to end.
    pub stations: Vec<FootingStation>,
}

/// Section of a [`FootingDiagram`], with the signs of [`FootingCutForces`].
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct FootingStation {
    /// From the first node, along the side.
    pub at: f64,
    /// Least and largest value per width.
    pub moment: [f64; 2],
    /// Least and largest value per width.
    pub shear: [f64; 2],
}

/// Moment of a [`ConcreteFooting`], per width of its bars.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FootingBending {
    /// `along` or `across`: that of the bars.
    pub direction: String,
    /// `bottom` or `top`: the face that it stretches.
    pub face: String,
    /// Case or combination.
    pub from: String,
    /// Column whose band takes it, across the row of a combined footing.
    #[serde(default)]
    pub node: Option<u32>,
    /// From the first node, along the row of a combined footing.
    #[serde(default)]
    pub at: Option<f64>,
    /// Mean over the width that has the bars.
    pub moment: f64,
    /// That the struts of shear give to the bars there, with `shear_tension`.
    #[serde(default)]
    pub tension: f64,
    /// By the section of that direction, with that tension.
    #[serde(default)]
    pub resisted: Option<f64>,
    /// Demand over strength: up to 1 it resists.
    #[serde(default)]
    pub utilization: Option<f64>,
}

/// Shear of a [`ConcreteFooting`], per width.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FootingShear {
    /// `along` or `across`.
    pub direction: String,
    /// Case or combination.
    pub from: String,
    /// Column whose band takes it, across the row of a combined footing.
    #[serde(default)]
    pub node: Option<u32>,
    /// From the first node, along the row of a combined footing.
    #[serde(default)]
    pub at: Option<f64>,
    /// Mean over the width of the footing.
    pub force: f64,
    /// By the section of that direction, if it gives a strength.
    #[serde(default)]
    pub resisted: Option<f64>,
    /// Demand over strength: up to 1 it resists.
    #[serde(default)]
    pub utilization: Option<f64>,
}

/// Shear of a [`ConcreteFooting`] on a perimeter around its column.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FootingPunching {
    /// Its column, in a combined footing.
    #[serde(default)]
    pub node: Option<u32>,
    /// From the faces of the column to the perimeter.
    pub distance: f64,
    /// Of the perimeter.
    pub length: f64,
    /// Case or combination.
    pub from: String,
    /// Through the perimeter, positive upward: the pressure inside is already off.
    pub shear: f64,
    /// About the sides of the footing at the node, by the right-hand rule.
    pub moments: [f64; 2],
    /// Largest stress, in magnitude.
    pub stress: f64,
    /// Where it is, from the node.
    pub point: [f64; 2],
    /// Stress that the concrete and its reinforcement resist.
    pub resisted: f64,
    /// Demand over strength: up to 1 it resists.
    pub utilization: f64,
}

/// Stress of a section of a [`ConcreteFooting`] in service.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FootingStress {
    /// Stress.
    pub stress: f64,
    /// `along` or `across`: that of the bars.
    pub direction: String,
    /// `bottom` or `top`: the face that it stretches.
    pub face: String,
    /// Case or combination.
    pub from: String,
    /// Column whose band takes it, across the row of a combined footing.
    #[serde(default)]
    pub node: Option<u32>,
    /// From the first node, along the row of a combined footing.
    #[serde(default)]
    pub at: Option<f64>,
    /// Per width.
    pub moment: f64,
}

/// Crack of a [`ConcreteFooting`] in service.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct FootingCrack {
    /// Width.
    pub width: f64,
    /// `along` or `across`: that of the bars.
    pub direction: String,
    /// `bottom` or `top`: the face that it stretches.
    pub face: String,
    /// Case or combination.
    pub from: String,
    /// Column whose band takes it, across the row of a combined footing.
    #[serde(default)]
    pub node: Option<u32>,
    /// From the first node, along the row of a combined footing.
    #[serde(default)]
    pub at: Option<f64>,
    /// Per width.
    pub moment: f64,
}

/// A wall of `retainingWalls`, per metre of length: each value in the case where it is worst.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RetainingWall {
    /// Wall ID.
    pub wall: String,
    /// Of the pressure of the soil on each face.
    pub coefficients: RetainingCoefficients,
    /// Each case compared with the ground, in the order given.
    #[serde(default)]
    pub cases: Vec<RetainingState>,
    /// Largest contact pressure.
    #[serde(default)]
    pub pressure: Option<RetainingPressure>,
    /// Smallest part of the base in contact.
    #[serde(default)]
    pub contact: Option<FootingContact>,
    /// About the tip where it is closest to tip, as moments per length.
    #[serde(default)]
    pub overturning: Option<FootingCheck>,
    /// Horizontal force per length.
    #[serde(default)]
    pub sliding: Option<FootingCheck>,
    /// Water against the weight, per length.
    #[serde(default)]
    pub uplift: Option<FootingCheck>,
    /// Vertical force per length against each method asked for; `area` is the effective width.
    #[serde(default)]
    pub bearing: Vec<FootingBearing>,
    /// Each action apart, if the wall asks for its `breakdown`.
    #[serde(default)]
    pub breakdown: Option<RetainingBreakdown>,
    /// Its sections without bars, in the order given.
    #[serde(default)]
    pub joints: Vec<RetainingJoint>,
    /// Forces for the bars of a wall with counterforts.
    #[serde(default)]
    pub counterforts: Option<RetainingCounterforts>,
    /// Of the soil on its heel.
    #[serde(default)]
    pub reinforcement: Option<Reinforcement>,
    /// Sections of its concrete, in the order stem, toe, heel, key.
    #[serde(default)]
    pub concrete: Vec<RetainingPart>,
    /// Cases that something in the ground cannot balance: they have no utilization there.
    #[serde(default)]
    pub unstable: Vec<String>,
}

/// Section of a [`RetainingWall`] without bars, each value in the case where it is worst.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RetainingJoint {
    /// Above the base.
    pub height: f64,
    /// Of the wall there.
    pub thickness: f64,
    /// Farthest force from the middle.
    #[serde(default)]
    pub eccentricity: Option<JointEccentricity>,
    /// Largest compression.
    #[serde(default)]
    pub compression: Option<JointStress>,
    /// Largest tension, if the joint gives its strength.
    #[serde(default)]
    pub tension: Option<JointStress>,
    /// Force per length.
    #[serde(default)]
    pub shear: Option<FootingCheck>,
}

/// Where the force of a [`RetainingJoint`] acts.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct JointEccentricity {
    /// Case.
    pub from: String,
    /// From the middle, positive toward the front.
    pub eccentricity: f64,
    /// Of the section that presses.
    pub length: f64,
}

/// Stress of a [`RetainingJoint`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct JointStress {
    /// Case.
    pub from: String,
    /// Stress.
    pub stress: f64,
    /// By the material, if the joint gives it.
    #[serde(default)]
    pub resisted: Option<f64>,
    /// Demand over strength: up to 1 it resists.
    #[serde(default)]
    pub utilization: Option<f64>,
}

/// Forces of a [`RetainingWall`] with counterforts, each in the case where it is worst.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RetainingCounterforts {
    /// Of the stem between them.
    pub stem: Vec<CounterfortMoment>,
    /// Of the heel between them.
    pub heel: Vec<CounterfortMoment>,
    /// Of one counterfort, at each height asked for.
    pub sections: Vec<CounterfortSection>,
    /// Largest force with which the heel pulls from a counterfort.
    #[serde(default)]
    pub heel_pull: Option<HeelPull>,
}

/// Largest moment of a slab between counterforts, per length.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CounterfortMoment {
    /// `counterfort` or `middle`, across the span; `foot` or `along`, the other way.
    pub place: String,
    /// Case.
    pub from: String,
    /// Moment.
    pub moment: f64,
    /// Face that it stretches: `front` or `back` in the stem, `bottom` or `top` in the heel.
    pub face: String,
    /// In the stem, above the base.
    #[serde(default)]
    pub height: Option<f64>,
    /// In the heel, from the stem.
    #[serde(default)]
    pub from_stem: Option<f64>,
}

/// Forces of one counterfort with its part of the stem, not per length.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CounterfortSection {
    /// Above the base.
    pub height: f64,
    /// From the front of the stem to the back of the counterfort.
    pub depth: f64,
    /// Case.
    pub from: String,
    /// Positive when it stretches the back.
    pub moment: f64,
    /// Positive toward the toe.
    pub shear: f64,
    /// Compression.
    pub compression: f64,
    /// Force per height with which the stem pulls from it.
    pub pull: f64,
}

/// Force per length with which the heel pulls from a counterfort.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct HeelPull {
    /// Case.
    pub from: String,
    /// Force.
    pub pull: f64,
    /// Where it is.
    pub from_stem: f64,
}

/// Reinforced soil of a [`RetainingWall`], per length.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Reinforcement {
    /// From the top down.
    pub layers: Vec<ReinforcementLayer>,
    /// Largest even pressure under it.
    #[serde(default)]
    pub base: Option<ReinforcementBase>,
}

/// Layer of a [`Reinforcement`], each value in the case where it is worst.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ReinforcementLayer {
    /// From the top of the facing.
    pub depth: f64,
    /// Height of facing that it holds.
    pub spacing: f64,
    /// Of its pressure over the vertical stress.
    pub coefficient: f64,
    /// From the facing to where it pulls most.
    pub active_length: f64,
    /// Behind that.
    pub embedded_length: f64,
    /// Pull per length against its strength.
    #[serde(default)]
    pub tension: Option<FootingCheck>,
    /// Pull per length against its joint with the facing.
    #[serde(default)]
    pub connection: Option<FootingCheck>,
    /// Pull per length against what the soil holds.
    #[serde(default)]
    pub pullout: Option<FootingCheck>,
}

/// Even pressure under a [`Reinforcement`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ReinforcementBase {
    /// Case.
    pub from: String,
    /// Pressure.
    pub pressure: f64,
    /// Centered on the force.
    pub width: f64,
}

/// A wall of `propped_walls` of `retainingWalls`, per length.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ProppedWall {
    /// Wall ID.
    pub wall: String,
    /// Of the pressure of each layer.
    #[serde(default)]
    pub coefficients: Vec<f64>,
    /// Each case, once with each seismic method if the earthquake acts in it.
    pub cases: Vec<ProppedCase>,
    /// Largest pressure under its strip.
    #[serde(default)]
    pub pressure: Option<ProppedPressure>,
    /// Horizontal force of its foot per length.
    #[serde(default)]
    pub sliding: Option<FootingCheck>,
    /// Its sections, in the order given.
    #[serde(default)]
    pub concrete: Vec<RetainingPart>,
    /// Cases that the ground cannot balance.
    #[serde(default)]
    pub unstable: Vec<String>,
}

/// A [`ProppedWall`] in one case.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ProppedCase {
    /// Case.
    pub case: String,
    /// `wood`, `ostadan`, `seed_whitman`, `candia_sitar`, or `mononobe_okabe`.
    #[serde(default)]
    pub seismic_method: Option<String>,
    /// From the top down.
    pub supports: Vec<ProppedSupport>,
    /// Forces of its foot.
    pub foot: ProppedFoot,
    /// Between supports, from the top down.
    pub spans: Vec<ProppedSpan>,
    /// Strip under it.
    #[serde(default)]
    pub footing: Option<ProppedFooting>,
}

/// What a support does to a [`ProppedWall`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ProppedSupport {
    /// From the top of the wall.
    pub depth: f64,
    /// Horizontal, positive when it holds the wall against the soil.
    pub reaction: f64,
    /// Force along an inclined support.
    pub along: f64,
}

/// Forces of a [`ProppedWall`] at its foot.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ProppedFoot {
    /// That what is under it resists.
    pub horizontal: f64,
    /// Downward.
    pub vertical: f64,
    /// Positive when it stretches the back.
    pub moment: f64,
}

/// A [`ProppedWall`] between two supports; depths are from its top.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ProppedSpan {
    /// Its upper end.
    pub top: f64,
    /// Its lower end.
    pub bottom: f64,
    /// Largest moment that stretches the back.
    pub back: ProppedMoment,
    /// Largest moment that stretches the front.
    pub front: ProppedMoment,
    /// Largest shear.
    pub shear: ProppedShear,
}

/// Moment of a [`ProppedSpan`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ProppedMoment {
    /// Moment.
    pub moment: f64,
    /// Where it is.
    pub depth: f64,
}

/// Shear of a [`ProppedSpan`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ProppedShear {
    /// Force.
    pub force: f64,
    /// Where it is.
    pub depth: f64,
}

/// Strip under a [`ProppedWall`] in one case.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ProppedFooting {
    /// Vertical force.
    pub vertical: f64,
    /// Place of the force from the front edge; `None` without equilibrium.
    #[serde(default)]
    pub from_front: Option<f64>,
    /// Under the front and the back edges.
    #[serde(default)]
    pub pressures: Option<[f64; 2]>,
    /// Part in contact.
    #[serde(default)]
    pub fraction: Option<f64>,
}

/// Largest pressure under a [`ProppedWall`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ProppedPressure {
    /// Case.
    pub from: String,
    /// Pressure.
    pub pressure: f64,
    /// Where it is, from the front edge.
    pub from_front: f64,
    /// Over the `pressure` of its soil: up to 1 it resists.
    #[serde(default)]
    pub utilization: Option<f64>,
}

/// Actions on a [`RetainingWall`] without their factors, and their sums in each case.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RetainingBreakdown {
    /// On the base.
    pub base: Vec<RetainingBaseAction>,
    /// At the foot of the stem.
    pub stem: Vec<RetainingStemAction>,
    /// On the toe, at the face of the stem; empty without a toe.
    #[serde(default)]
    pub toe: Vec<RetainingSlabAction>,
    /// On the heel, at the face of the stem; empty without a heel.
    #[serde(default)]
    pub heel: Vec<RetainingSlabAction>,
    /// Along both faces.
    pub pressures: RetainingPressures,
    /// Every case that the wall names, with its factors.
    pub cases: Vec<RetainingSums>,
}

/// One action on the base of a wall, per length. Moments are about the tip of the toe.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RetainingBaseAction {
    /// Name of its factor, or `concrete_inertia` or `soil_inertia`.
    pub action: String,
    /// Force, positive downward.
    pub vertical: f64,
    /// Moment of the vertical force, positive when it holds the wall down.
    pub restoring: f64,
    /// Force, positive toward the toe.
    pub horizontal: f64,
    /// Moment of the horizontal force, positive when it tips the wall over its toe.
    pub overturning: f64,
}

/// One action at the foot of the stem of a wall, per length.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RetainingStemAction {
    /// As in [`RetainingBaseAction`].
    pub action: String,
    /// Axial force.
    pub compression: f64,
    /// Positive toward the toe.
    pub shear: f64,
    /// Positive when it stretches the face on the side of the heel.
    pub moment: f64,
}

/// One action on the toe or the heel of a wall, per length.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RetainingSlabAction {
    /// As in [`RetainingBaseAction`].
    pub action: String,
    /// Positive upward.
    pub force: f64,
    /// Positive when it stretches the bottom.
    pub moment: f64,
}

/// Pressures on a wall.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RetainingPressures {
    /// On the vertical plane through the tip of the heel.
    pub plane: RetainingFace,
    /// On the back of the stem.
    pub stem: RetainingFace,
}

/// Pressures on a face of a wall. Depths are from the surface at that face.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RetainingFace {
    /// Of the crack that cohesion opens.
    pub crack_depth: f64,
    /// One per action, without its factor.
    pub actions: Vec<RetainingFacePressure>,
}

/// Pressure of one action on a face of a wall.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RetainingFacePressure {
    /// `earth`, `surcharge`, `water`, or `seismic`.
    pub action: String,
    /// Of the force from the horizontal, rad, positive downward.
    pub inclination: f64,
    /// From the surface down.
    pub segments: Vec<RetainingSegment>,
}

/// Linear piece of a pressure.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RetainingSegment {
    /// Upper depth.
    pub top: f64,
    /// Lower depth.
    pub bottom: f64,
    /// Pressure at `top`.
    pub at_top: f64,
    /// Pressure at `bottom`.
    pub at_bottom: f64,
}

/// Sums of the actions on a wall in one case, with its factors and per length.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RetainingSums {
    /// Case.
    pub case: String,
    /// On the base, positive downward.
    pub vertical: f64,
    /// About the tip of the toe, positive when it holds the wall down.
    pub moment: f64,
    /// Positive toward the toe.
    pub horizontal: f64,
    /// At the foot of the stem.
    pub stem: RetainingStemSum,
    /// About both tips of the base.
    pub overturning: RetainingTips,
    /// `[a, b]`: the contact pressure at `x` from the tip of the toe is `max(0, a + b·x)`.
    /// `None` without equilibrium, as the slabs.
    #[serde(default)]
    pub plane: Option<[f64; 2]>,
    /// The toe, at the face of the stem.
    #[serde(default)]
    pub toe: Option<RetainingSlabSum>,
    /// The heel, at the face of the stem.
    #[serde(default)]
    pub heel: Option<RetainingSlabSum>,
    /// Up the stem, from its foot to its top, if the wall asks for `stations`.
    #[serde(default)]
    pub stem_stations: Vec<RetainingStemStation>,
    /// Along the toe, from the face of the stem to its tip.
    #[serde(default)]
    pub toe_stations: Vec<RetainingSlabStation>,
    /// Along the heel, from the face of the stem to its tip.
    #[serde(default)]
    pub heel_stations: Vec<RetainingSlabStation>,
}

/// Forces in a section of the stem of a wall. See [`RetainingStemSum`].
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct RetainingStemStation {
    /// Above the base.
    pub height: f64,
    /// Axial force.
    pub compression: f64,
    /// Positive toward the toe.
    pub shear: f64,
    /// Positive when it stretches the face on the side of the heel.
    pub moment: f64,
}

/// Forces in a section of the toe or the heel of a wall, with those of the ground and the key.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct RetainingSlabStation {
    /// From the face of the stem.
    pub from_face: f64,
    /// Of what is beyond the section, positive upward.
    pub force: f64,
    /// Positive when it stretches the bottom.
    pub moment: f64,
}

/// As [`RetainingStemAction`].
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct RetainingStemSum {
    /// Axial force.
    pub compression: f64,
    /// Positive toward the toe.
    pub shear: f64,
    /// Positive when it stretches the face on the side of the heel.
    pub moment: f64,
}

/// Moments about both tips of the base of a wall.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct RetainingTips {
    /// About that of the toe.
    pub toe: RetainingTip,
    /// About that of the heel.
    pub heel: RetainingTip,
}

/// Moments about a tip of the base of a wall, without resistance factors.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct RetainingTip {
    /// That tip the wall.
    pub demand: f64,
    /// That hold it.
    pub resisting: f64,
}

/// Toe or heel of a wall at the face of the stem in one case.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct RetainingSlabSum {
    /// What the ground pushes.
    pub contact: RetainingCut,
    /// What the key brings.
    pub key_moment: f64,
    /// With every action.
    pub total: RetainingCut,
}

/// As [`RetainingSlabAction`].
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct RetainingCut {
    /// Positive upward.
    pub force: f64,
    /// Positive when it stretches the bottom.
    pub moment: f64,
}

/// Coefficients of a [`RetainingWall`], one per layer.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RetainingCoefficients {
    /// On the vertical plane through the tip of the heel.
    pub plane: Vec<f64>,
    /// On the back of the stem.
    pub stem: Vec<f64>,
    /// Passive, of the soil in front.
    #[serde(default)]
    pub front: Vec<f64>,
    /// What the earthquake adds to `plane`.
    #[serde(default)]
    pub plane_increments: Vec<f64>,
    /// What the earthquake adds to `stem`.
    #[serde(default)]
    pub stem_increments: Vec<f64>,
    /// What the earthquake adds to `front`.
    #[serde(default)]
    pub front_increments: Vec<f64>,
}

/// A [`RetainingWall`] in one case, per length.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RetainingState {
    /// Case.
    pub case: String,
    /// Factored vertical force on the base.
    pub vertical: f64,
    /// Factored horizontal force, positive toward the toe.
    pub horizontal: f64,
    /// That the ground in front resists, in `sliding`.
    pub passive: f64,
    /// Place of the resultant from the tip of the toe; `None` without equilibrium.
    #[serde(default)]
    pub from_toe: Option<f64>,
    /// Contact pressure under the tips of the toe and of the heel.
    #[serde(default)]
    pub pressures: Option<[f64; 2]>,
    /// Part of the base in contact.
    #[serde(default)]
    pub fraction: Option<f64>,
}

/// Largest pressure under a [`RetainingWall`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RetainingPressure {
    /// Case.
    pub from: String,
    /// Pressure.
    pub pressure: f64,
    /// Where it is, from the tip of the toe.
    pub from_toe: f64,
    /// Over the `pressure` of its soil: up to 1 it resists.
    #[serde(default)]
    pub utilization: Option<f64>,
}

/// Section of the concrete of a [`RetainingWall`] or of a [`ProppedWall`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RetainingPart {
    /// `stem`, `toe`, `heel`, or `key`; `wall` in a [`ProppedWall`].
    pub part: String,
    /// Of a section of the stem, above the base.
    #[serde(default)]
    pub height: Option<f64>,
    /// Of a section of a [`ProppedWall`], from its top.
    #[serde(default)]
    pub depth: Option<f64>,
    /// ID of its section.
    #[serde(default)]
    pub section: Option<String>,
    /// One for each face that needs bars.
    pub bending: Vec<RetainingBending>,
    /// Largest shear.
    #[serde(default)]
    pub shear: Option<RetainingShear>,
    /// Largest compression of the concrete in service.
    #[serde(default)]
    pub concrete_stress: Option<RetainingStress>,
    /// Largest tension of the bars in service.
    #[serde(default)]
    pub steel_stress: Option<RetainingStress>,
    /// Widest crack in service.
    #[serde(default)]
    pub crack_width: Option<RetainingCrack>,
    /// Options that its section took.
    #[serde(default)]
    pub chosen: Option<ChosenOptions>,
}

/// Bending of a [`RetainingPart`], per length.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RetainingBending {
    /// Face that it stretches: `front` or `back` in the stem and the key, and `bottom` or `top`
    /// in the toe and the heel.
    pub face: String,
    /// Case.
    pub from: String,
    /// Moment.
    pub moment: f64,
    /// Axial force, negative in compression.
    #[serde(default)]
    pub axial: f64,
    /// That the struts of shear give to the bars there, with `shear_tension`.
    #[serde(default)]
    pub tension: f64,
    /// Moment that the section resists with that axial force and tension.
    #[serde(default)]
    pub resisted: Option<f64>,
    /// Demand over strength when the three grow together: up to 1 it resists.
    #[serde(default)]
    pub utilization: Option<f64>,
}

/// Shear of a [`RetainingPart`], per length.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RetainingShear {
    /// Case.
    pub from: String,
    /// Force.
    pub force: f64,
    /// By the section, if it gives a strength.
    #[serde(default)]
    pub resisted: Option<f64>,
    /// Demand over strength: up to 1 it resists.
    #[serde(default)]
    pub utilization: Option<f64>,
}

/// Stress of a [`RetainingPart`] in service.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RetainingStress {
    /// Stress.
    pub stress: f64,
    /// Face that the moment stretches.
    pub face: String,
    /// Case.
    pub from: String,
    /// Per length.
    pub moment: f64,
    /// Axial force per length, negative in compression.
    #[serde(default)]
    pub axial: f64,
}

/// Crack of a [`RetainingPart`] in service.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RetainingCrack {
    /// Width.
    pub width: f64,
    /// Face that the moment stretches.
    pub face: String,
    /// Case.
    pub from: String,
    /// Per length.
    pub moment: f64,
    /// Axial force per length, negative in compression.
    #[serde(default)]
    pub axial: f64,
}

/// A net of `cableNetwork`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CableNetwork {
    /// Net ID.
    pub network: String,
    /// Shape found, if it was asked for.
    #[serde(default)]
    pub form: Option<CableForm>,
    /// Cases, in the order given.
    #[serde(default)]
    pub cases: Vec<CableCase>,
    /// Greatest forces of each member over all the points of all the cases.
    #[serde(default)]
    pub members: Vec<CableExtremes>,
}

/// Shape of a [`CableNetwork`] in equilibrium with the loads of its form.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CableForm {
    /// Where each node is.
    pub nodes: Vec<CableFormNode>,
    /// How each member is in it.
    pub members: Vec<CableFormMember>,
    /// Steps of the relaxation.
    #[serde(default)]
    pub steps: Option<u32>,
}

/// Node of a [`CableForm`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CableFormNode {
    /// Node ID.
    pub node: String,
    /// Global coordinates.
    pub position: [f64; 3],
}

/// Member of a [`CableForm`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CableFormMember {
    /// Member ID.
    pub member: String,
    /// Between its nodes.
    pub length: f64,
    /// Axial, positive in tension.
    pub force: f64,
    /// Force over length.
    #[serde(default)]
    pub force_density: Option<f64>,
    /// Length to cut it, without force; `None` without the `ea` of every member.
    #[serde(default)]
    pub unstressed_length: Option<f64>,
}

/// Equilibria of a [`CableNetwork`] under one case.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CableCase {
    /// Case ID.
    pub case: String,
    /// In the order of the path.
    pub points: Vec<CablePoint>,
    /// Limit and bifurcation points that the arc length passed.
    #[serde(default)]
    pub critical: Vec<CableCritical>,
    /// Both sides of the path that crosses at the first bifurcation.
    #[serde(default)]
    pub branches: Vec<CableBranch>,
    /// Why the path ends before what was asked.
    #[serde(default)]
    pub stopped: Option<String>,
}

/// Path that leaves a [`CableCase`] at a bifurcation.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CableBranch {
    /// 1 along the mode of the bifurcation, and −1 against it.
    pub side: f64,
    /// From the bifurcation.
    pub points: Vec<CablePoint>,
    /// Critical points on it.
    #[serde(default)]
    pub critical: Vec<CableCritical>,
    /// Why it ends before what was asked.
    #[serde(default)]
    pub stopped: Option<String>,
}

/// One equilibrium.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CablePoint {
    /// Factor of the variable loads.
    pub load_factor: f64,
    /// Corrections of Newton.
    pub iterations: u32,
    /// Negative eigenvalues of the tangent: with one or more, it is unstable under dead load.
    pub negative: usize,
    /// Zero eigenvalues, as those of a slack part.
    pub zero: usize,
    /// Whether a critical point lies between the previous point and this one; `None` if it was
    /// not asked for or could not be known.
    #[serde(default)]
    pub passed_critical: Option<bool>,
    /// All the nodes in a complete point; if not, those of `path_nodes`.
    #[serde(default)]
    pub nodes: Vec<CableNode>,
    /// Only in a complete point.
    #[serde(default)]
    pub members: Vec<CableMember>,
}

impl CablePoint {
    /// Whether it stands under dead load.
    pub fn is_stable(&self) -> bool {
        self.negative == 0 && self.zero == 0
    }
}

/// Node of a [`CablePoint`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CableNode {
    /// Node ID.
    pub node: String,
    /// From the shape of reference: the one given, or the one found.
    pub displacement: [f64; 3],
    /// Force of its support on it.
    #[serde(default)]
    pub reaction: Option<[f64; 3]>,
}

/// Member of a [`CablePoint`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CableMember {
    /// Member ID.
    pub member: String,
    /// Axial at each end, positive in tension.
    pub forces: [f64; 2],
    /// Of a cable with load: from its chord, along the load.
    #[serde(default)]
    pub sag: Option<f64>,
}

/// Limit or bifurcation point.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CableCritical {
    /// `limit`, where the load turns, or `bifurcation`, where another path crosses.
    pub kind: String,
    /// Factor of the variable loads.
    pub load_factor: f64,
    /// Eigenvalues that change sign there.
    pub multiplicity: usize,
    /// Every node.
    pub nodes: Vec<CableMode>,
}

/// Node of a [`CableCritical`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CableMode {
    /// Node ID.
    pub node: String,
    /// From the shape of reference.
    pub displacement: [f64; 3],
    /// Motion that needs no force, of unit norm over all the nodes and without units.
    pub mode: [f64; 3],
}

/// Greatest forces of a member over the points of all the cases.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CableExtremes {
    /// Member ID.
    pub member: String,
    /// Greatest tension; `None` if it never has any.
    #[serde(default)]
    pub tension: Option<CablePeak>,
    /// Greatest compression, negative.
    #[serde(default)]
    pub compression: Option<CablePeak>,
}

/// Force of a [`CableExtremes`] and where it is.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CablePeak {
    /// Axial.
    pub force: f64,
    /// Case.
    pub from: String,
    /// Factor of its variable loads.
    pub load_factor: f64,
    /// Over the resistance of the member: up to 1 it resists.
    #[serde(default)]
    pub utilization: Option<f64>,
}

/// A line of `powerLines`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PowerLine {
    /// Line ID.
    pub line: String,
    /// Between each two anchored towers.
    pub sections: Vec<LineSection>,
    /// In the order given.
    pub states: Vec<LineState>,
    /// Greatest tension at a support.
    #[serde(default)]
    pub worst_tension: Option<LineTension>,
    /// Greatest sag.
    #[serde(default)]
    pub worst_sag: Option<LineSag>,
    /// String that leans most.
    #[serde(default)]
    pub worst_swing: Option<LineSwing>,
}

/// How a [`PowerLine`] was strung between two anchored towers.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct LineSection {
    /// First and last.
    pub towers: [String; 2],
    /// Level span that represents the section.
    pub ruling_span: f64,
    /// Horizontal, when it was strung.
    pub tension: f64,
    /// Weather of the limit that gave that tension.
    #[serde(default)]
    pub governs: Option<String>,
    /// Conductor of each span without force, at temperature zero and without permanent strain.
    pub unstressed_lengths: Vec<f64>,
}

/// A [`PowerLine`] in one state.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct LineState {
    /// State ID.
    pub state: String,
    /// Those that are not broken, in order.
    pub spans: Vec<LineSpan>,
    /// All of them.
    pub towers: Vec<LineTower>,
}

/// Conductor of a span.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct LineSpan {
    /// At its ends.
    pub towers: [String; 2],
    /// Horizontal, along the span.
    pub tension: f64,
    /// From the chord, along the load.
    pub sag: f64,
    /// Whole tension at each end.
    pub support_tensions: [f64; 2],
    /// Angle of its plane from the vertical, rad.
    pub swing: f64,
    /// Stretched.
    pub length: f64,
    /// Its lowest point.
    pub lowest: [f64; 3],
    /// As many as `curve_points`, from end to end.
    #[serde(default)]
    pub points: Vec<[f64; 3]>,
}

/// Tower in a [`LineState`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct LineTower {
    /// Tower ID.
    pub tower: String,
    /// Of the conductor and the string on it.
    pub force: [f64; 3],
    /// Where the conductor is held.
    pub clamp: [f64; 3],
    /// Angle of its string from the vertical, rad.
    #[serde(default)]
    pub swing: Option<f64>,
}

/// Greatest tension of a [`PowerLine`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct LineTension {
    /// At the support.
    pub tension: f64,
    /// State.
    pub from: String,
    /// Of the span.
    pub towers: [String; 2],
    /// Over the strength of the conductor.
    #[serde(default)]
    pub utilization: Option<f64>,
}

/// Greatest sag of a [`PowerLine`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct LineSag {
    /// Sag.
    pub sag: f64,
    /// State.
    pub from: String,
    /// Of the span.
    pub towers: [String; 2],
}

/// Greatest swing of a string of a [`PowerLine`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct LineSwing {
    /// Angle from the vertical, rad.
    pub swing: f64,
    /// State.
    pub from: String,
    /// Tower.
    pub tower: String,
}

/// Areas `As` of a profile that deform in shear, `γ = V / (G As)`.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct ElasticShearAreas {
    /// For the shear along y and along z: `Asy` and `Asz` of a section.
    pub along: [f64; 2],
    /// For the shear that goes with bending about the strong and about the weak axis.
    pub principal: [f64; 2],
}

/// Properties of a steel profile. `y` is its height and `z` its width.
///
/// `iy` is about y, so it grows with the width, and `iz` about z, so it grows with the height:
/// in an upright I the strong axis is z.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SteelProfile {
    /// Profile ID.
    pub profile: String,
    /// Area.
    pub area: f64,
    /// Centroid `[y, z]` from the origin of the shape.
    pub centroid: [f64; 2],
    /// `∫z²dA` about the centroid.
    pub iy: f64,
    /// `∫y²dA` about the centroid.
    pub iz: f64,
    /// `∫yz dA` about the centroid.
    pub iyz: f64,
    /// Second moments of area about the strong and the weak axis.
    pub principal: [f64; 2],
    /// Angle from y toward z to the weak axis, rad.
    pub angle: f64,
    /// Shear center `[y, z]` from the origin of the shape.
    pub shear_center: [f64; 2],
    /// Torsion constant.
    pub torsion: f64,
    /// Warping constant.
    pub warping: f64,
    /// Parameters of monosymmetry for bending about the strong and the weak axis, lengths.
    pub monosymmetry: [f64; 2],
    /// Elastic moduli about the strong and the weak axis, each for the positive side and the
    /// negative one.
    pub elastic_moduli: [[f64; 2]; 2],
    /// Plastic moduli about the strong and the weak axis.
    pub plastic_moduli: [f64; 2],
    /// Flat width and thickness of each wall.
    pub walls: Vec<[f64; 2]>,
    /// If the profile asks for them.
    #[serde(default)]
    pub elastic_shear_areas: Option<ElasticShearAreas>,
}

/// A steel member compared with its loads.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SteelMember {
    /// ID in `steelMembers`.
    #[serde(default)]
    pub id: Option<String>,
    /// ID in the structure.
    #[serde(default)]
    pub member: Option<u32>,
    /// Profile, or the lightest of its options that resists.
    pub profile: String,
    /// With several options, whether one resists; otherwise `profile` is the heaviest.
    #[serde(default)]
    pub enough: Option<bool>,
    /// Largest of `checks`: up to 1 it resists. `None` without loads.
    #[serde(default)]
    pub utilization: Option<f64>,
    /// Name of that check.
    #[serde(default)]
    pub cause: Option<String>,
    /// What the walls let the section reach in bending about the strong and the weak axis:
    /// `plastic`, `partial`, `elastic`, `effective`, or `slender`.
    pub walls: [String; 2],
    /// Each check where it is worst.
    pub checks: Vec<SteelCheck>,
    /// Strengths of each span.
    pub spans: Vec<SteelSpan>,
}

/// A check of a [`SteelMember`] where it is worst.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SteelCheck {
    /// `tension`, `compression`, `bending_strong`, `bending_weak`, `shear_y`, `shear_z`,
    /// `torsion`, `interaction`, or `section`.
    pub check: String,
    /// Demand over strength: up to 1 it resists.
    pub utilization: f64,
    /// Load, case, or combination.
    pub from: String,
    /// x/L.
    pub position: f64,
    /// Extreme of a spectrum: `maximum` or `minimum`.
    #[serde(default)]
    pub side: Option<String>,
    /// Its span, if there are several.
    #[serde(default)]
    pub range: Option<[f64; 2]>,
    /// `[N, Vy, Vz, T, My, Mz]` there.
    pub force: [f64; 6],
    /// Force or moment compared, about the principal axes; `None` when it is not one alone.
    #[serde(default)]
    pub demand: Option<f64>,
    /// Its strength.
    #[serde(default)]
    pub resisted: Option<f64>,
    /// Ratios of axial force and of the moments about the strong and the weak axis in
    /// `interaction`, the moments with their growth.
    #[serde(default)]
    pub ratios: Option<[f64; 3]>,
    /// Root of the strength of the section over the critical load.
    #[serde(default)]
    pub slenderness: Option<f64>,
    /// What buckling leaves of the strength of the section.
    #[serde(default)]
    pub reduction: Option<f64>,
    /// How it buckles in compression: `strong`, `weak`, or `twist`.
    #[serde(default)]
    pub mode: Option<String>,
}

/// Strengths of a span of a [`SteelMember`], and the elastic loads that buckle it.
///
/// Pairs of moments are for the positive and the negative sign.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SteelSpan {
    /// Part of the length, x/L.
    pub range: [f64; 2],
    /// Tension.
    pub tension: f64,
    /// Compression; `None` with a slender wall without `effective_width`, as the moments.
    #[serde(default)]
    pub compression: Option<f64>,
    /// How it buckles: `strong`, `weak`, or `twist`.
    #[serde(default)]
    pub mode: Option<String>,
    /// Moment about the strong axis.
    pub bending_strong: [Option<f64>; 2],
    /// Moment about the weak axis.
    pub bending_weak: [Option<f64>; 2],
    /// Shear along y and z; `None` where no wall carries it.
    pub shear: [Option<f64>; 2],
    /// Uniform torsion.
    #[serde(default)]
    pub torsion: Option<f64>,
    /// Elastic compressions: about the strong axis, about the weak one, and with twist.
    pub critical_forces: [Option<f64>; 3],
    /// Elastic moments about the strong axis; `None` if they do not buckle it.
    pub critical_moments: [Option<f64>; 2],
}

/// A slope of `slopes`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Slope {
    /// Slope ID.
    pub slope: String,
    /// By states, then surfaces, then methods.
    pub solutions: Vec<SlopeSolution>,
    /// One for each method that has a factor.
    pub lowest: Vec<SlopeLowest>,
    /// One for each method in the states with `required_factor`.
    #[serde(default)]
    pub states: Vec<SlopeState>,
}

/// Lowest factor of a method in a state of a [`Slope`], next to the one required.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SlopeState {
    /// Where it is.
    #[serde(flatten)]
    pub lowest: SlopeLowest,
    /// That of the state.
    pub required_factor: f64,
    /// The one required over the lowest.
    pub utilization: f64,
}

/// First two stages of a rapid drawdown; the last one is the factor of its [`SlopeSolution`].
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct SlopeStages {
    /// Factor of safety of the ground when it consolidated.
    pub before: f64,
    /// With undrained strengths, without looking at the drained ones.
    pub undrained: f64,
}

/// Factor of safety of a slip surface by a method.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SlopeSolution {
    /// State.
    pub state: String,
    /// `fellenius`, `bishop`, `janbu`, `spencer`, or `morgenstern_price`.
    pub method: String,
    /// `given`, `critical` for the circle of the search, or `refined`.
    pub kind: String,
    /// ID of the surface given, or of the one refined.
    #[serde(default)]
    pub surface: Option<String>,
    /// Factor of safety, without the correction of Janbu.
    #[serde(default)]
    pub factor: Option<f64>,
    /// In a state with `consolidated_in`.
    #[serde(default)]
    pub stages: Option<SlopeStages>,
    /// Why there is no factor, or no critical coefficient.
    #[serde(default)]
    pub reason: Option<String>,
    /// Scale λ of the side forces.
    #[serde(default)]
    pub side_ratio: Option<f64>,
    /// Factor by which Janbu multiplied his.
    #[serde(default)]
    pub correction: Option<f64>,
    /// Upper end and toe of the slip surface.
    #[serde(default)]
    pub ends: Option<[[f64; 2]; 2]>,
    /// Greatest vertical depth.
    #[serde(default)]
    pub depth: Option<f64>,
    /// Of the critical circle.
    #[serde(default)]
    pub center: Option<[f64; 2]>,
    /// Of the critical circle.
    #[serde(default)]
    pub radius: Option<f64>,
    /// Of a refined polyline.
    #[serde(default)]
    pub points: Vec<[f64; 2]>,
    /// Surfaces tried.
    #[serde(default)]
    pub evaluated: Option<usize>,
    /// The toe or the crest ended at a limit of its range, which is to be widened.
    #[serde(default)]
    pub at_limit: Option<[bool; 2]>,
    /// Forces that the ground cannot give.
    #[serde(default)]
    pub doubts: Vec<SlopeDoubt>,
    /// Horizontal seismic coefficient that brings the factor to 1.
    #[serde(default)]
    pub critical_coefficient: Option<f64>,
    /// One for each record.
    #[serde(default)]
    pub displacements: Vec<SlopeDisplacement>,
    /// With `forces`.
    #[serde(default)]
    pub slices: Vec<SlopeSlice>,
    /// With `anchor_forces`: those that cross the surface.
    #[serde(default)]
    pub anchors: Vec<SlopePull>,
}

/// Anchor that crosses a slip surface, per length of slope.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SlopePull {
    /// Its ID.
    pub anchor: String,
    /// That it can give there, not divided by the factor of safety.
    pub force: f64,
    /// What limits it: `tendon`, `pullout`, or `head`.
    pub limit: String,
    /// Its length past the surface.
    pub beyond: f64,
}

/// Lowest factor of a method in a [`Slope`]; it may have doubts.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SlopeLowest {
    /// Method.
    pub method: String,
    /// State.
    pub state: String,
    /// As in [`SlopeSolution`].
    pub kind: String,
    /// Factor of safety.
    pub factor: f64,
    /// ID, if it was given.
    #[serde(default)]
    pub surface: Option<String>,
}

/// Reason not to trust a factor of safety.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SlopeDoubt {
    /// `base_tension`, `small_m_alpha`, `side_tension`, or `thrust_outside`.
    pub kind: String,
    /// Where, as two `x`.
    pub range: [f64; 2],
    /// Lowest value of `small_m_alpha`.
    #[serde(default)]
    pub lowest: Option<f64>,
}

/// Forces of a slice per length of slope, from the upper end to the toe.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SlopeSlice {
    /// `x` of its base.
    pub ends: [f64; 2],
    /// Of its base, rad, positive down toward the toe.
    pub inclination: f64,
    /// Of its base.
    pub length: f64,
    /// Total, on its base.
    pub normal: f64,
    /// Part of it that the pore water carries.
    pub pore: f64,
    /// Strength divided by the factor of safety.
    pub shear: f64,
    /// Horizontal, at its downhill side.
    #[serde(default)]
    pub side_normal: Option<f64>,
    /// Vertical, at its downhill side.
    #[serde(default)]
    pub side_shear: Option<f64>,
    /// Level where `side_normal` acts.
    #[serde(default)]
    pub thrust: Option<f64>,
    /// It has its undrained strength, and `pore` is 0.
    #[serde(default)]
    pub undrained: bool,
}

/// Sliding block of Newmark under a record.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SlopeDisplacement {
    /// Record.
    pub record: String,
    /// When it stops.
    pub displacement: f64,
    /// Largest velocity, length per s.
    pub peak_velocity: f64,
    /// The worse sense is the opposite one to the record.
    pub reversed: bool,
}

/// A long slope of `slopes`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct InfiniteSlope {
    /// Slope ID.
    pub slope: String,
    /// Factor of safety.
    pub factor: f64,
    /// Horizontal seismic coefficient that brings the factor to 1, negative if it fails without earthquake.
    pub critical_coefficient: f64,
    /// One for each record.
    #[serde(default)]
    pub displacements: Vec<SlopeDisplacement>,
}

/// Lowest factor of a correlation in a [`LiquefactionProfile`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct LiquefactionLowest {
    /// Correlation.
    pub correlation: String,
    /// Earthquake.
    pub earthquake: String,
    /// Layer.
    pub layer: String,
    /// Factor of safety.
    pub factor: f64,
}

/// A profile of `liquefaction`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct LiquefactionProfile {
    /// Profile ID.
    pub profile: String,
    /// By earthquakes, then correlations.
    pub results: Vec<LiquefactionResult>,
    /// One for each correlation that has a factor.
    pub lowest: Vec<LiquefactionLowest>,
}

/// A profile in an earthquake by a correlation.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct LiquefactionResult {
    /// Earthquake.
    pub earthquake: String,
    /// Correlation.
    pub correlation: String,
    /// In the order given.
    pub layers: Vec<LiquefactionLayer>,
    /// Of Iwasaki, from 0 to 100.
    pub potential_index: f64,
    /// As the pore water drains.
    pub settlement: f64,
}

/// A layer in an earthquake by a correlation. The measurements keep the units of the correlation.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct LiquefactionLayer {
    /// Layer ID.
    pub layer: String,
    /// `sand`, `too_dense`, `clay`, `above_water`, or `excluded`; only a sand has a factor.
    pub state: String,
    /// Of the measurement.
    #[serde(default)]
    pub depth: Option<f64>,
    /// Vertical.
    #[serde(default)]
    pub total_stress: Option<f64>,
    /// Vertical.
    #[serde(default)]
    pub effective_stress: Option<f64>,
    /// Stress reduction with depth.
    #[serde(default)]
    pub reduction: Option<f64>,
    /// Cyclic, of the earthquake.
    #[serde(default)]
    pub stress_ratio: Option<f64>,
    /// Measurement at 100 kPa: blows, tip over 100 kPa, or m/s.
    #[serde(default)]
    pub normalized: Option<f64>,
    /// That of the equivalent clean sand.
    #[serde(default)]
    pub clean_sand: Option<f64>,
    /// 1 for a magnitude of 7.5.
    #[serde(default)]
    pub magnitude_factor: Option<f64>,
    /// 1 for 100 kPa.
    #[serde(default)]
    pub overburden_factor: Option<f64>,
    /// Cyclic, with both factors.
    #[serde(default)]
    pub resistance: Option<f64>,
    /// `resistance` over `stress_ratio`.
    #[serde(default)]
    pub factor: Option<f64>,
    /// Largest; `None` where the relation gives no bound.
    #[serde(default)]
    pub shear_strain: Option<f64>,
    /// As the pore water drains.
    #[serde(default)]
    pub volume_strain: Option<f64>,
}

/// A wall of `sheetWalls`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SheetWall {
    /// Wall ID.
    pub wall: String,
    /// By states, then methods.
    #[serde(default)]
    pub equilibrium: Vec<SheetWallEquilibrium>,
    /// One for each method that balances some state.
    #[serde(default)]
    pub governing: Vec<SheetWallGoverning>,
    /// In their order.
    #[serde(default)]
    pub stages: Vec<SheetWallStage>,
    /// Largest values among the stages.
    #[serde(default)]
    pub peaks: Option<SheetWallPeaks>,
    /// Why the stages cannot be held.
    #[serde(default)]
    pub reason: Option<String>,
}

/// Net pressure on a wall between two depths, linear, positive toward the excavation.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct WallPressure {
    /// Upper depth.
    pub top: f64,
    /// Lower depth.
    pub bottom: f64,
    /// Pressure there.
    pub at_top: f64,
    /// Pressure there.
    pub at_bottom: f64,
}

/// Least wall that balances in a state, per length.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SheetWallEquilibrium {
    /// State.
    pub state: String,
    /// `cantilever`, `cantilever_blum`, `free_earth`, or `fixed_earth`.
    pub method: String,
    /// Its depth from the top of the wall.
    #[serde(default)]
    pub toe: Option<f64>,
    /// Under the bottom of the excavation.
    #[serde(default)]
    pub embedment: Option<f64>,
    /// Horizontal, toward the retained ground.
    #[serde(default)]
    pub support_force: Option<f64>,
    /// That stands for the ground under the toe.
    #[serde(default)]
    pub toe_force: Option<f64>,
    /// Section with the largest moment.
    #[serde(default)]
    pub largest_moment: Option<WallSection>,
    /// Section with the largest shear.
    #[serde(default)]
    pub largest_shear: Option<WallSection>,
    /// At equal parts of the wall.
    #[serde(default)]
    pub stations: Vec<WallSection>,
    /// Net one.
    #[serde(default)]
    pub pressure: Vec<WallPressure>,
    /// Why nothing balances it.
    #[serde(default)]
    pub reason: Option<String>,
}

/// Forces of an embedded wall at a depth, per length, just below a support.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct WallSection {
    /// Depth.
    pub depth: f64,
    /// Sum of the forces above, positive toward the excavation.
    pub shear: f64,
    /// Positive with tension on the retained side.
    pub moment: f64,
}

/// Largest values of a method among the states of a [`SheetWall`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SheetWallGoverning {
    /// Method.
    pub method: String,
    /// Embedment.
    pub embedment: f64,
    /// Its state.
    pub embedment_state: String,
    /// Per length.
    pub moment: f64,
    /// Its state.
    pub moment_state: String,
    /// Per length.
    pub shear: f64,
    /// Its state.
    pub shear_state: String,
    /// Per length.
    #[serde(default)]
    pub support_force: Option<f64>,
    /// Its state.
    #[serde(default)]
    pub support_state: Option<String>,
}

/// Force of a support, per length.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SupportForce {
    /// Support ID.
    pub support: String,
    /// Horizontal.
    pub force: f64,
}

/// Pressures of the soil on a wall, effective where it drains.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SoilPressures {
    /// Depth.
    pub depth: f64,
    /// On the retained side.
    pub behind: f64,
    /// On the side of the excavation.
    pub front: f64,
}

/// End of a stage of a [`SheetWall`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SheetWallStage {
    /// Stage ID.
    pub stage: String,
    /// From the top to the toe.
    pub points: Vec<WallPoint>,
    /// Force of the soil in front over its passive limit.
    pub passive_used: f64,
    /// Those in place.
    pub supports: Vec<SupportForce>,
    /// With `soil_pressures`.
    #[serde(default)]
    pub soil: Vec<SoilPressures>,
}

/// Point of a wall by stages, per length.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct WallPoint {
    /// Depth.
    pub depth: f64,
    /// Toward the excavation, from before the works.
    pub deflection: f64,
    /// Just below, sum of the forces above.
    pub shear: f64,
    /// Positive with tension on the retained side.
    pub moment: f64,
}

/// Largest force of a support among the stages, per length.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SupportPeak {
    /// Support ID.
    pub support: String,
    /// Its stage.
    pub stage: String,
    /// Horizontal.
    pub force: f64,
    /// Over its strength, if it has one.
    #[serde(default)]
    pub utilization: Option<f64>,
}

/// Largest values among the stages of a [`SheetWall`], per length.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SheetWallPeaks {
    /// Deflection.
    pub deflection: f64,
    /// Its stage.
    pub deflection_stage: String,
    /// Its depth.
    pub deflection_depth: f64,
    /// Moment.
    pub moment: f64,
    /// Its stage.
    pub moment_stage: String,
    /// Its depth.
    pub moment_depth: f64,
    /// Shear.
    pub shear: f64,
    /// Its stage.
    pub shear_stage: String,
    /// Its depth.
    pub shear_depth: f64,
    /// Force of the soil in front over its passive limit.
    pub passive_used: f64,
    /// Its stage.
    pub passive_stage: String,
    /// One for each support, in their order.
    pub supports: Vec<SupportPeak>,
}

/// Bottom of an excavation in clay: factors of safety against heave.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ExcavationBottom {
    /// Bottom ID.
    pub bottom: String,
    /// Of Skempton, for `bjerrum_eide`.
    pub bearing_factor: f64,
    /// Of Bjerrum and Eide.
    pub bjerrum_eide: f64,
    /// Of Terzaghi; `None` if the ground beside holds by itself.
    #[serde(default)]
    pub terzaghi: Option<f64>,
}

/// Factors of safety against the water that goes up into an excavation.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ExcavationPiping {
    /// ID.
    pub piping: String,
    /// Critical gradient over that at the surface.
    pub exit_factor: f64,
    /// Weight of the prism of Terzaghi over the push of the water.
    pub prism_factor: f64,
}

/// Anchor whose bond starts behind the wedge.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct AnchorLength {
    /// Anchor ID.
    pub anchor: String,
    /// Without margin.
    pub free_length: f64,
}

/// Record that shakes the surface most.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SiteLargest {
    /// Record.
    pub record: String,
    /// Length per s².
    pub surface_acceleration: f64,
}

/// Response spectrum of a record.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RecordSpectrum {
    /// Its record.
    pub record: String,
    /// Ratio to the critical damping.
    pub damping: f64,
    /// One per period, in the order given.
    pub points: Vec<SpectrumPoint>,
}

/// Greatest responses of an oscillator, without sign.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct SpectrumPoint {
    /// Undamped period, s.
    pub period: f64,
    /// Relative displacement.
    pub displacement: f64,
    /// Relative velocity.
    pub velocity: f64,
    /// Absolute acceleration.
    pub acceleration: f64,
    /// `ω²` times the displacement, which `responseSpectrum` takes.
    pub pseudo_acceleration: f64,
}

/// Ground with a grid of stone columns.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct StoneColumns {
    /// Its id.
    pub id: String,
    /// Area of a column over that of its cell.
    pub area_ratio: f64,
    /// Of all the layers.
    pub settlement: f64,
    /// Settlement without columns.
    pub untreated: f64,
    /// From the top down.
    pub layers: Vec<ImprovedLayer>,
    /// Load that makes the columns bulge, if asked.
    pub bulging: Option<ColumnBulging>,
}

/// A layer with stone columns, by Priebe.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ImprovedLayer {
    /// `n0`, with a stone that does not shorten.
    pub basic: f64,
    /// `n1`, with one that does.
    pub compressible: f64,
    /// `fd`.
    pub depth_factor: f64,
    /// `n2`, the settlement without columns over the one with them.
    pub factor: f64,
    /// Stress on the column over that on the soil.
    pub stress_ratio: f64,
    /// Part of the load on the columns, for the strength.
    pub share: f64,
    /// Of both as one soil, rad.
    pub friction_angle: f64,
    /// Of both as one soil.
    pub cohesion: f64,
    /// Of the layer.
    pub settlement: f64,
    /// Without columns.
    pub untreated: f64,
}

/// Largest stresses on the top of a grid of stone columns.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ColumnBulging {
    /// On the columns.
    pub column: f64,
    /// On the soil.
    pub soil: f64,
    /// Mean of both.
    pub load: f64,
    /// Index of the layer where they bulge.
    pub layer: usize,
}

/// Cell of a grid of rigid inclusions in equilibrium.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RigidInclusions {
    /// Its id.
    pub id: String,
    /// Area of an inclusion over that of its cell.
    pub area_ratio: f64,
    /// At the top of the platform.
    pub settlement: f64,
    /// Without inclusions.
    pub untreated: f64,
    /// Settlement of the heads.
    pub head: f64,
    /// Settlement of the soil beside them.
    pub soil: f64,
    /// Stress on the heads.
    pub head_stress: f64,
    /// Largest one that the platform can give.
    pub head_limit: f64,
    /// Part of the load on the heads.
    pub efficacy: f64,
    /// Depth from the heads where the soil stops hanging from the inclusion.
    pub neutral_plane: Option<f64>,
    /// Largest force of an inclusion.
    pub largest_force: f64,
    /// That force over its area.
    pub largest_stress: f64,
    /// Friction under the neutral plane and toe, at their limits.
    pub resistance: f64,
    /// Stress under the toe.
    pub toe_stress: f64,
    /// From the top of the platform down.
    pub stations: Vec<InclusionStation>,
}

/// A cell of rigid inclusions at a depth.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct InclusionStation {
    /// From the heads down, negative in the platform.
    pub depth: f64,
    /// Settlement of the inclusion, or of the platform over it.
    pub inclusion: f64,
    /// Settlement of the soil.
    pub soil: f64,
    /// Compression of the inclusion, or of the platform over it.
    pub force: f64,
    /// Vertical stress that the load adds to the soil.
    pub stress: f64,
}

/// A footing of `soilStructure`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SoilStructure {
    /// Its id.
    pub id: String,
    /// One for each of its frequencies.
    pub impedances: Vec<Impedance>,
    /// One for each of its structures.
    pub structures: Vec<CoupledStructure>,
}

/// Ground under a footing that shakes at a frequency.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Impedance {
    /// 1/s.
    pub frequency: f64,
    /// `ω·B/Vs`, with half of the short side.
    pub reduced_frequency: f64,
    /// One for each DOF, along the sides of the footing.
    pub springs: Vec<GroundSpring>,
}

/// One of the springs of an [`Impedance`].
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct GroundSpring {
    /// Component.
    #[serde(deserialize_with = "dof")]
    pub dof: Dof,
    /// Force per length, or moment per rad.
    pub stiffness: f64,
    /// Part of critical damping that the waves take away.
    pub radiation: f64,
    /// Stiffness by time, with the damping of the ground too.
    pub dashpot: f64,
}

/// A structure of one mass on a [`SoilStructure`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CoupledStructure {
    /// Its id.
    pub id: String,
    /// On its ground, s.
    pub period: f64,
    /// That period over the one with a fixed base.
    pub lengthening: f64,
    /// Of both together, a part of critical damping.
    pub damping: f64,
    /// Part of it that the ground gives.
    pub foundation_damping: f64,
    /// Ground at the period.
    pub ground: Impedance,
}

/// A test of `soilTests` with all that comes from it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SoilTest {
    /// Its id.
    pub id: String,
    /// `sample`, `blow_count`, `cone`, `shear_wave`, `oedometer`, or `shear_strength`.
    pub kind: String,
    /// What the cone says that the soil behaves as.
    pub behaviour: Option<String>,
    /// Group of the unified system, of a sample with sieves.
    pub unified: Option<SoilTestUnified>,
    /// Group of AASHTO, of a sample with sieves.
    pub aashto: Option<SoilTestAashto>,
    /// In the order found.
    pub values: Vec<SoilTestValue>,
}

impl SoilTest {
    /// The first value of a quantity: the measured, calculated, or fitted one before those of
    /// the correlations.
    pub fn value(&self, quantity: &str) -> Option<f64> {
        let found = self.values.iter().find(|v| v.quantity == quantity);
        found.map(|v| v.value)
    }

    /// What a correlation gave.
    pub fn estimate(&self, correlation: &str) -> Option<&SoilTestValue> {
        let same = |v: &&SoilTestValue| v.correlation.as_deref() == Some(correlation);
        self.values.iter().find(same)
    }
}

/// Group of the unified system.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct SoilTestUnified {
    /// Such as `SP-SM`.
    pub symbol: String,
    /// Such as `poorly graded sand with silt`.
    pub name: String,
}

/// Group of AASHTO.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct SoilTestAashto {
    /// Such as `A-2-6`.
    pub group: String,
    /// Group index.
    pub index: u32,
}

/// A value of a test.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SoilTestValue {
    /// Such as `friction_angle`.
    pub quantity: String,
    /// In the unit of its dimension; an angle in rad.
    pub value: f64,
    /// `ratio`, `angle`, `stress`, `unit_weight`, or `velocity`.
    pub dimension: String,
    /// `measured`, `assumed`, `calculated`, `fitted`, or `estimated`.
    pub origin: String,
    /// The one that estimated it.
    pub correlation: Option<String>,
    /// Where that correlation has data.
    pub range: Option<String>,
    /// Whether this value is there; `None` if its source gives no limit.
    pub in_range: Option<bool>,
}

/// A column of `siteResponse`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SiteColumn {
    /// Column ID.
    pub column: String,
    /// In the order given.
    pub records: Vec<SiteMotion>,
    /// `None` without any response.
    #[serde(default)]
    pub largest: Option<SiteLargest>,
}

/// A [`SiteColumn`] under a record.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SiteMotion {
    /// Record.
    pub record: String,
    /// Largest, length per s².
    #[serde(default)]
    pub surface_acceleration: Option<f64>,
    /// Largest at the top of the rock under the soil, length per s².
    #[serde(default)]
    pub rock_acceleration: Option<f64>,
    /// Times that the waves were solved.
    #[serde(default)]
    pub iterations: Option<usize>,
    /// From the surface down.
    #[serde(default)]
    pub layers: Vec<SiteLayer>,
    /// Of the surface over the record, one for each frequency.
    #[serde(default)]
    pub amplification: Vec<f64>,
    /// Of the surface, with `histories`, length per s².
    #[serde(default)]
    pub accelerations: Vec<f64>,
    /// Why there is no response.
    #[serde(default)]
    pub reason: Option<String>,
}

/// Layer of a [`SiteColumn`] under a record.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SiteLayer {
    /// Layer ID.
    pub layer: String,
    /// Largest shear strain in its middle.
    pub strain: f64,
    /// Largest shear stress in its middle.
    pub stress: f64,
    /// Shear modulus that goes with the strain.
    pub modulus: f64,
    /// That goes with the strain, as a fraction.
    pub damping: f64,
    /// Largest at its top, length per s².
    pub acceleration: f64,
}

/// A pile alone of `piles`. Depths are from the ground surface, and lists follow the order of
/// the loads.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Pile {
    /// Pile ID.
    pub pile: String,
    /// By each of its capacities.
    #[serde(default)]
    pub capacities: Vec<PileCapacity>,
    /// Drag force of ground that settles.
    #[serde(default)]
    pub neutral_planes: Vec<PileNeutralPlane>,
    /// Under each axial load.
    #[serde(default)]
    pub settlements: Vec<PileSettlement>,
    /// Load against settlement, for each settlement of the toe asked for.
    #[serde(default)]
    pub settlement_curve: Vec<PileCurvePoint>,
    /// Under each lateral load, on p-y curves.
    #[serde(default)]
    pub lateral: Vec<PileLateral>,
    /// Worst lateral load by Broms.
    #[serde(default)]
    pub broms: Option<PileBroms>,
    /// Axial load that buckles it.
    #[serde(default)]
    pub buckling: Option<PileBuckling>,
}

/// Largest demand on a pile, and what resists it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PileUse {
    /// Load.
    pub from: String,
    /// Without sign.
    pub demand: f64,
    /// `None` when the input does not say it.
    #[serde(default)]
    pub resisted: Option<f64>,
    /// Demand over strength: up to 1 it resists.
    #[serde(default)]
    pub utilization: Option<f64>,
}

/// Axial capacity of a [`Pile`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PileCapacity {
    /// Its ID.
    pub capacity: String,
    /// Shaft in compression, without factors.
    pub shaft: f64,
    /// Shaft in tension, without factors; `None` when a layer has no `tension_ratio`.
    #[serde(default)]
    pub shaft_in_tension: Option<f64>,
    /// Without factors.
    pub toe: f64,
    /// Of the pile, less the push of the water.
    pub weight: f64,
    /// Largest load that presses the head, with the factors.
    pub compression: f64,
    /// Largest load that pulls the head, with the factors.
    #[serde(default)]
    pub tension: Option<f64>,
    /// Unit friction in compression along the pile.
    pub friction: Vec<PileFriction>,
    /// Largest load that presses.
    #[serde(default)]
    pub in_compression: Option<PileUse>,
    /// Largest load that pulls.
    #[serde(default)]
    pub in_tension: Option<PileUse>,
}

/// Unit friction of a [`Pile`] in a straight line between two depths.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PileFriction {
    /// Top and bottom.
    pub depths: [f64; 2],
    /// At both, as a stress.
    pub resistance: [f64; 2],
}

/// Drag force of a [`Pile`] under a permanent load.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PileNeutralPlane {
    /// Load.
    pub from: String,
    /// Why nothing holds this load; `None` when `state` has the results.
    #[serde(default)]
    pub failure: Option<String>,
    /// Neutral plane.
    #[serde(flatten)]
    pub state: Option<PileDrag>,
}

/// Neutral plane of a [`Pile`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PileDrag {
    /// Where the ground stops hanging from the pile.
    pub depth: f64,
    /// Friction that hangs from it.
    pub drag_force: f64,
    /// Load and drag force, at the neutral plane.
    pub largest_force: f64,
    /// At the toe.
    pub toe_force: f64,
}

/// A [`Pile`] under an axial load.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PileSettlement {
    /// Load.
    pub from: String,
    /// Why nothing holds this load; `None` when `state` has the results.
    #[serde(default)]
    pub failure: Option<String>,
    /// Forces and settlements.
    #[serde(flatten)]
    pub state: Option<PileTransfer>,
}

/// Load that a [`Pile`] leaves in the ground.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PileTransfer {
    /// Of the head.
    pub settlement: f64,
    /// At the toe.
    pub toe_load: f64,
    /// Of the toe.
    pub toe_settlement: f64,
    /// Along the pile, positive when it presses.
    pub largest_force: f64,
    /// Where it is.
    pub largest_force_depth: f64,
    /// Depth where the ground stops hanging from the pile, if it does.
    #[serde(default)]
    pub neutral_plane: Option<f64>,
    /// From the head to the toe, with `profile`.
    #[serde(default)]
    pub stations: Vec<PileAxialStation>,
}

/// Point of a [`Pile`] under an axial load.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PileAxialStation {
    /// Depth.
    pub depth: f64,
    /// Positive when it presses.
    pub force: f64,
    /// Of the pile.
    pub settlement: f64,
    /// As a stress, positive when it holds the pile.
    pub friction: f64,
}

/// Point of the load-settlement curve of a [`Pile`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PileCurvePoint {
    /// On the head.
    pub load: f64,
    /// Of the head.
    pub settlement: f64,
    /// At the toe.
    pub toe_load: f64,
    /// Of the toe.
    pub toe_settlement: f64,
}

/// A [`Pile`] under a lateral load.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PileLateral {
    /// Load.
    pub from: String,
    /// Why nothing holds this load; `None` when `state` has the results.
    #[serde(default)]
    pub failure: Option<String>,
    /// Deflection and forces.
    #[serde(flatten)]
    pub state: Option<PileBending>,
}

/// Deflection and forces of a [`Pile`]. Moments are positive as that of a positive lateral force
/// above the head.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PileBending {
    /// Of the head.
    pub displacement: f64,
    /// Of the head, rad.
    pub slope: f64,
    /// At the head.
    pub head_moment: f64,
    /// Largest one, with its sign.
    pub moment: f64,
    /// Where it is.
    pub moment_depth: f64,
    /// Largest one, with its sign.
    pub shear: f64,
    /// Where it is.
    pub shear_depth: f64,
    /// Whether the ground passed the last point of a curve, whose resistance it keeps.
    pub beyond_curves: bool,
    /// From the head to the toe, with `profile`.
    #[serde(default)]
    pub stations: Vec<PileStation>,
}

/// Point of a [`Pile`] under a lateral load.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PileStation {
    /// Depth.
    pub depth: f64,
    /// Sideways.
    pub displacement: f64,
    /// Slope, rad.
    pub slope: f64,
    /// Bending moment.
    pub moment: f64,
    /// Horizontal force on the section.
    pub shear: f64,
    /// Force of the ground on the pile, per length.
    pub ground: f64,
}

/// Lateral load of a [`Pile`] against its ultimate one by Broms.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PileBroms {
    /// Load.
    pub from: String,
    /// Without sign.
    pub demand: f64,
    /// With its factor.
    pub resisted: f64,
    /// Demand over strength: up to 1 it resists.
    pub utilization: f64,
    /// `short`, `intermediate`, or `long`.
    pub failure_mode: String,
    /// Largest one in the ground under the ultimate load, without its factor.
    pub moment: f64,
    /// Where it is.
    pub moment_depth: f64,
    /// At a fixed head.
    pub head_moment: f64,
}

/// Buckling of a [`Pile`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PileBuckling {
    /// Of a perfect elastic pile, without any factor.
    pub critical_load: f64,
    /// Of the pinned column with the same critical load.
    pub effective_length: f64,
    /// Effective length over the radius of gyration, if the pile has `area`.
    pub slenderness: Option<f64>,
    /// Each load against the critical one.
    pub loads: Vec<PileBucklingLoad>,
}

/// A load of [`PileBuckling`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PileBucklingLoad {
    /// Load.
    pub from: String,
    /// Compression at the head over the critical load; 0 if it pulls.
    pub ratio: f64,
}

/// A group of `piles`: each load, and the largest forces of each pile and of the cap among the loads
/// in equilibrium.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PileGroup {
    /// Group ID.
    pub group: String,
    /// In the order given.
    pub loads: Vec<PileGroupLoad>,
    /// In the order of the group.
    pub piles: Vec<PileExtremes>,
    /// Vertical sections of the cap.
    #[serde(default)]
    pub sections: Vec<CapSection>,
    /// Control perimeters of the cap.
    #[serde(default)]
    pub punching: Vec<CapPunching>,
    /// From the column to each pile.
    #[serde(default)]
    pub struts: Vec<CapStrut>,
    /// Between the piles.
    #[serde(default)]
    pub ties: Vec<CapTie>,
    /// Loads that struts from the column cannot carry.
    #[serde(default)]
    pub struts_failures: Vec<CapStrutsFailure>,
    /// The group as a block.
    #[serde(default)]
    pub block: Option<PileBlock>,
    /// Its concrete.
    #[serde(default)]
    pub concrete: Option<GroupConcrete>,
}

/// Concrete of a [`PileGroup`] against its loads.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct GroupConcrete {
    /// Those whose head has a section.
    #[serde(default)]
    pub piles: Vec<PileConcrete>,
    /// Vertical sections of the cap.
    #[serde(default)]
    pub cuts: Vec<CapCut>,
    /// Perimeters around the columns and the piles.
    #[serde(default)]
    pub punching: Vec<CapPerimeter>,
    /// Between the piles.
    #[serde(default)]
    pub ties: Vec<CapTieUse>,
    /// The same ties against their anchorage, if it was given.
    #[serde(default)]
    pub anchorages: Vec<CapTieUse>,
    /// The worst end of the strut of each pile, if its strength was given.
    #[serde(default)]
    pub struts: Vec<CapStress>,
    /// Pressure of the piles and of the column, for those with a strength.
    #[serde(default)]
    pub nodes: Vec<CapStress>,
    /// Loads that nothing holds, which are not compared.
    #[serde(default)]
    pub unstable: Vec<String>,
}

/// A reinforced concrete section compared all along a pile of a [`PileGroup`], as in
/// [`ConcreteMember`]. Positions go from 0 at the head to 1 at the toe.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PileConcrete {
    /// Pile ID.
    pub pile: String,
    /// Section ID.
    pub section: String,
    /// Axial force and moments.
    #[serde(default)]
    pub strength: Option<ConcreteBending>,
    /// Stirrups, with shear and torsion together.
    #[serde(default)]
    pub stirrups: Option<ConcreteShear>,
    /// Concrete struts, with shear and torsion together.
    #[serde(default)]
    pub struts: Option<ConcreteShear>,
    /// Shear and torsion that the section resists without stirrups.
    #[serde(default)]
    pub plain: Option<ConcreteShear>,
    /// Shear and torsion that nothing in the section resists, so they are not checked.
    #[serde(default)]
    pub unresisted: Option<Unresisted>,
    /// Compression of the concrete under service loads.
    #[serde(default)]
    pub concrete_stress: Option<ServiceStress>,
    /// Tension of the bars under service loads.
    #[serde(default)]
    pub steel_stress: Option<ServiceStress>,
    /// Wall of its profiles nearest to its local buckling under service loads.
    #[serde(default)]
    pub wall_stress: Option<ServiceWall>,
    /// Widest crack.
    #[serde(default)]
    pub crack_width: Option<ServiceCrack>,
    /// Bars and stirrups taken, when the section has options.
    #[serde(default)]
    pub chosen: Option<ChosenOptions>,
}

/// A section of the cap of a [`PileGroup`], per length.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CapCut {
    /// One of the sections of the cap.
    pub cut: String,
    /// Section ID.
    pub section: String,
    /// One for each face that needs bars.
    pub bending: Vec<RetainingBending>,
    /// Largest shear.
    #[serde(default)]
    pub shear: Option<RetainingShear>,
    /// Largest compression of the concrete in service.
    #[serde(default)]
    pub concrete_stress: Option<RetainingStress>,
    /// Largest tension of the bars in service.
    #[serde(default)]
    pub steel_stress: Option<RetainingStress>,
    /// Widest crack in service.
    #[serde(default)]
    pub crack_width: Option<RetainingCrack>,
    /// Options that its section took.
    #[serde(default)]
    pub chosen: Option<ChosenOptions>,
}

/// Shear around a column or a pile in the cap of a [`PileGroup`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CapPerimeter {
    /// Its column.
    #[serde(default)]
    pub column: Option<String>,
    /// Its pile.
    #[serde(default)]
    pub pile: Option<String>,
    /// From the faces of the column or pile to the perimeter.
    pub distance: f64,
    /// Of the perimeter.
    pub length: f64,
    /// Load.
    pub from: String,
    /// Through the perimeter, positive upward: what the piles and the weight take inside is already off.
    pub shear: f64,
    /// About x and y at the center, by the right-hand rule.
    pub moments: [f64; 2],
    /// Largest stress, in magnitude.
    pub stress: f64,
    /// Where it is, from the center.
    pub point: [f64; 2],
    /// Stress that the concrete and its reinforcement resist.
    pub resisted: f64,
    /// Demand over strength: up to 1 it resists.
    pub utilization: f64,
}

/// Largest tension of a tie of a [`PileGroup`] against its bars.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CapTieUse {
    /// Piles that it joins.
    pub piles: [String; 2],
    /// Load.
    pub from: String,
    /// Tension.
    pub demand: f64,
    /// What its bars resist.
    pub resisted: f64,
    /// Demand over strength: up to 1 it resists.
    pub utilization: f64,
}

/// Largest compression of a strut or a node of a [`PileGroup`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CapStress {
    /// Its pile.
    #[serde(default)]
    pub pile: Option<String>,
    /// Its column, for that node.
    #[serde(default)]
    pub column: Option<String>,
    /// End of the strut: `pile` or `column`.
    #[serde(default)]
    pub end: Option<String>,
    /// Load.
    pub from: String,
    /// Stress; none when the resultant leaves the column.
    #[serde(default)]
    pub demand: Option<f64>,
    /// Stress that the concrete resists.
    pub resisted: f64,
    /// Demand over strength: up to 1 it resists.
    #[serde(default)]
    pub utilization: Option<f64>,
}

/// A [`PileGroup`] under one load.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PileGroupLoad {
    /// Its ID.
    pub load: String,
    /// Everything on the cap, with its weight.
    pub force: [f64; 3],
    /// About the origin.
    pub moment: [f64; 3],
    /// Why nothing holds this load; `None` when `state` has the results.
    #[serde(default)]
    pub failure: Option<String>,
    /// Movement and forces.
    #[serde(flatten)]
    pub state: Option<PileGroupState>,
}

/// A [`PileGroup`] in equilibrium.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PileGroupState {
    /// Of the cap at the origin.
    pub displacement: [f64; 3],
    /// Of the cap, rad.
    pub rotation: [f64; 3],
    /// In the order of the group.
    pub piles: Vec<PileForce>,
}

/// Head of a pile of a [`PileGroup`] under one load, with the sideways values in its planes 1 and 2.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PileForce {
    /// Pile ID.
    pub pile: String,
    /// Positive when it presses.
    pub axial: f64,
    /// Along the pile.
    pub settlement: f64,
    /// Sideways.
    pub displacement: [f64; 2],
    /// Sideways.
    pub shear: [f64; 2],
    /// Positive as that of a positive shear above the head.
    pub moment: [f64; 2],
    /// Around the pile.
    pub torsion: f64,
    /// Whether the cap came off it.
    pub separated: bool,
}

/// Largest forces of a pile of a [`PileGroup`], each with the load that governs.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PileExtremes {
    /// Pile ID.
    pub pile: String,
    /// `None` if it never presses.
    #[serde(default)]
    pub compression: Option<PileUse>,
    /// `None` if nothing pulls it.
    #[serde(default)]
    pub tension: Option<PileUse>,
    /// At the head, both planes together.
    #[serde(default)]
    pub shear: Option<PileUse>,
    /// Both planes together.
    #[serde(default)]
    pub moment: Option<PileMoment>,
}

/// Largest moment of a pile of a [`PileGroup`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PileMoment {
    /// Load.
    pub from: String,
    /// Moment.
    pub demand: f64,
    /// From the head down the pile. `None` when the stiffness came as numbers: the moment is that of
    /// the head.
    #[serde(default)]
    pub distance: Option<f64>,
}

/// Vertical section of the cap of a [`PileGroup`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CapSection {
    /// Section ID.
    pub section: String,
    /// Of the cap there; `None` without a load in equilibrium.
    #[serde(default)]
    pub width: Option<f64>,
    /// Largest moment that pulls at the bottom.
    #[serde(default)]
    pub bottom: Option<CapForce>,
    /// Largest moment that pulls at the top.
    #[serde(default)]
    pub top: Option<CapForce>,
    /// Largest shear.
    #[serde(default)]
    pub shear: Option<CapForce>,
}

/// Forces of a whole [`CapSection`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CapForce {
    /// Load.
    pub from: String,
    /// Positive when it pulls at the bottom.
    pub moment: f64,
    /// Of the part beyond, positive upward.
    pub shear: f64,
    /// Positive when it pulls.
    pub axial: f64,
}

/// Control perimeter of the cap of a [`PileGroup`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CapPunching {
    /// Its ID.
    pub punching: String,
    /// Its corners.
    pub outline: Vec<[f64; 2]>,
    /// With the largest vertical force.
    #[serde(default)]
    pub force: Option<CapPunchingForce>,
    /// With the largest moment.
    #[serde(default)]
    pub moment: Option<CapPunchingForce>,
}

/// Forces of everything inside a [`CapPunching`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CapPunchingForce {
    /// Load.
    pub from: String,
    /// Vertical, negative when a column presses.
    pub force: f64,
    /// About x and y at the centre of the column or pile.
    pub moment: [f64; 2],
}

/// Strut of the cap of a [`PileGroup`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CapStrut {
    /// Pile where it ends.
    pub pile: String,
    /// Load.
    pub from: String,
    /// Compression.
    pub force: f64,
    /// With the horizontal, rad.
    pub angle: f64,
    /// Upper node.
    pub top: [f64; 2],
}

/// Tie of the cap of a [`PileGroup`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CapTie {
    /// Piles that it joins.
    pub piles: [String; 2],
    /// Load.
    pub from: String,
    /// Tension.
    pub force: f64,
}

/// Load that the struts of a [`PileGroup`] cannot carry.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct CapStrutsFailure {
    /// Load.
    pub from: String,
    /// Why.
    pub failure: String,
}

/// A [`PileGroup`] as a block.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PileBlock {
    /// What the sum of the piles holds.
    #[serde(default)]
    pub piles: Option<f64>,
    /// What the block holds.
    #[serde(default)]
    pub block: Option<f64>,
    /// Largest vertical load against the least of both.
    #[serde(default)]
    pub in_compression: Option<PileUse>,
    /// Largest one.
    #[serde(default)]
    pub settlement: Option<PileBlockSettlement>,
}

/// Settlement of a [`PileGroup`] as a block.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PileBlockSettlement {
    /// Load.
    pub from: String,
    /// Vertical.
    pub load: f64,
    /// Settlement.
    pub settlement: f64,
}

/// A truss of struts and ties compared with the loads of a strip, in the case that loads it
/// most, or with a demand of `concreteSections`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ConcreteTruss {
    /// Truss ID.
    pub truss: String,
    /// Strip ID; `None` without a structure.
    #[serde(default)]
    pub strip: Option<String>,
    /// Case or combination, or demand without a structure.
    pub from: String,
    /// Demand over strength, with what the forces out of the plane and the torsion use of the
    /// section: up to 1 the part resists.
    pub utilization: f64,
    /// `[N, V, M]` at the start of the strip.
    #[serde(default)]
    pub force: Option<[f64; 3]>,
    /// Bars in the order of the design, in one of the ways to balance the demand.
    pub bars: Vec<TrussBarForce>,
    /// Nodes, in the same way to balance it, when the truss has `concrete`.
    #[serde(default)]
    pub nodes: Vec<TrussNodeUse>,
    /// What the truss does not resist in a strip.
    #[serde(default)]
    pub outside: Option<TrussOutside>,
    /// Areas taken, when a tie has several or the engine chooses the nodes.
    #[serde(default)]
    pub chosen: Option<ChosenTies>,
}

/// Busiest face of a node of a [`ConcreteTruss`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct TrussNodeUse {
    /// Node ID.
    pub id: String,
    /// Compression on the face over its strength.
    pub utilization: f64,
    /// Place along and across the strip, only with `grid`.
    #[serde(default)]
    pub at: Option<[f64; 2]>,
    /// Sides along and across the strip, only with `grid`.
    #[serde(default)]
    pub size: Option<[f64; 2]>,
}

/// Largest forces of a strip, in any place and case, that a truss does not resist.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct TrussOutside {
    /// Shear out of the plane.
    pub shear: f64,
    /// Moment out of the plane, with what slenderness adds.
    pub moment: f64,
    /// Torsion.
    pub torsion: f64,
    /// What they use of the section in the case of the record; `None` without a section.
    #[serde(default)]
    pub utilization: Option<f64>,
}

/// Areas of the ties with least steel that resist every demand.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ChosenTies {
    /// Those that some bar has.
    pub ties: Vec<ChosenTie>,
    /// Volume of steel in all their bars.
    pub volume: f64,
    /// Whether they resist; if not, they are the largest ones.
    pub enough: bool,
}

/// Area taken for a tie.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ChosenTie {
    /// Tie ID.
    pub id: String,
    /// Place in `areas`, from 0.
    pub option: usize,
    /// Area.
    pub area: f64,
}

/// Force of one bar of a [`ConcreteTruss`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct TrussBarForce {
    /// Bar ID.
    pub id: String,
    /// Tension positive.
    pub force: f64,
    /// Force over the strength of the bar in that sense.
    pub utilization: f64,
    /// IDs of its nodes, only with `grid`.
    #[serde(default)]
    pub nodes: Option<[String; 2]>,
}

/// Deepest compressed zone of a wall that bends toward a direction, with the axial force of a
/// case and strength without reduction factors.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct WallSway {
    /// Direction of the compressed side.
    pub toward: [f64; 3],
    /// Case or combination.
    pub from: String,
    /// `maximum` or `minimum`, only in a combination with a spectrum.
    #[serde(default)]
    pub side: Option<String>,
    /// 0 at the lower level and 1 at the upper one.
    pub position: f64,
    /// Axial force.
    pub axial: f64,
    /// From the compressed face to the neutral axis.
    pub depth: f64,
    /// Length of the section along the direction.
    pub length: f64,
    /// Bending strength with that axial force.
    pub moment: f64,
}

/// Bars and stirrups with least steel that resist, among the options of a section.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ChosenOptions {
    /// One per group of bars with options.
    pub bars: Vec<ChosenBars>,
    /// One per web with options.
    pub stirrups: Vec<ChosenStirrups>,
    /// Area of all the bars of the section.
    pub bar_area: f64,
    /// Whether they resist. If no option does, they are those with most steel.
    pub enough: bool,
}

/// Option of a group of bars.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct ChosenBars {
    /// Group, from 0, in the order of the section.
    pub group: usize,
    /// Option, from 0, in the order of the group.
    pub option: usize,
    /// Area of each bar.
    pub area: f64,
    /// Number of bars.
    pub count: usize,
}

/// Option of the stirrups of a web.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ChosenStirrups {
    /// Web ID.
    pub web: String,
    /// Option, from 0, in the order of the web.
    pub option: usize,
    /// Area of all their legs.
    pub area: f64,
    /// Number of legs.
    pub legs: usize,
    /// Distance between stirrups.
    pub spacing: f64,
}

/// Largest deflection of a reinforced concrete beam, with its cracks.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ConcreteDeflection {
    /// Beam ID.
    pub id: String,
    /// Case or combination.
    pub from: String,
    /// Length of the beam.
    pub length: f64,
    /// Distance from its start.
    pub position: f64,
    /// Along local y and z.
    pub deflection: [f64; 2],
    /// Largest share of the cracked state along the beam, 0 to 1.
    pub cracked: f64,
}

/// Part of the forces of a place that an entry of `infill_pushes` adds.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct InfillPart {
    /// ID of the entry.
    pub id: String,
    /// `[Vy, Vz]`.
    pub shear: [f64; 2],
    /// `[My, Mz]`.
    pub moment: [f64; 2],
}

/// Where bending with axial force uses most of a section.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ConcreteBending {
    /// Case or combination.
    pub from: String,
    /// `maximum` or `minimum`, only in a combination with a spectrum.
    #[serde(default)]
    pub side: Option<String>,
    /// x/L from the first node.
    pub position: f64,
    /// Demand over strength: up to 1 it resists.
    pub utilization: f64,
    /// `[N, My, Mz]` compared.
    pub force: [f64; 3],
    /// Tendons that the section has there.
    #[serde(default)]
    pub tendons: Vec<SectionTendon>,
    /// What the section resists when the three forces grow together.
    #[serde(default)]
    pub resisted: Option<ResistedForces>,
    /// What infills push, already in the forces.
    #[serde(default)]
    pub infills: Vec<InfillPart>,
}

/// Point of the strength of a section.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ResistedForces {
    /// `[N, My, Mz]`, with its factor.
    pub force: [f64; 3],
    /// Reduction factor already in `force`.
    pub factor: f64,
    /// Direction of the most compressed face, rad from local y toward z.
    pub angle: f64,
    /// Strain of that face, negative in compression.
    pub face_strain: f64,
    /// Strain of the farthest bar or profile, positive in tension.
    pub bar_strain: f64,
    /// Whether the compression cap governs.
    pub capped: bool,
    /// Wall of the profiles that loses most by local buckling.
    #[serde(default)]
    pub wall: Option<BuckledWall>,
}

/// Wall of a profile compared with its local buckling.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct BuckledWall {
    /// Position of its profile in the section, from 0.
    pub profile: usize,
    /// Its ID in `local_buckling`.
    pub id: String,
    /// Largest compression.
    pub stress: f64,
    /// Critical value of that compression.
    pub critical: f64,
    /// Buckling coefficient.
    pub coefficient: f64,
    /// Square root of `stress` over `critical`.
    pub slenderness: f64,
    /// What works, from its curve: 1 is all. In service the wall counts whole.
    pub share: f64,
}

/// Where a wall of the profiles is nearest to its local buckling under service loads.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ServiceWall {
    /// Case or combination.
    pub from: String,
    /// `maximum` or `minimum`, only in a combination with a spectrum.
    #[serde(default)]
    pub side: Option<String>,
    /// x/L from the first node.
    pub position: f64,
    /// `[N, My, Mz]`.
    pub force: [f64; 3],
    /// The wall.
    pub wall: BuckledWall,
    /// Tendons that the section has there.
    #[serde(default)]
    pub tendons: Vec<SectionTendon>,
    /// What infills push, already in the forces.
    #[serde(default)]
    pub infills: Vec<InfillPart>,
}

/// Where shear and torsion use most of the stirrups or of the struts.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ConcreteShear {
    /// Case or combination.
    pub from: String,
    /// `maximum` or `minimum`, only in a combination with a spectrum.
    #[serde(default)]
    pub side: Option<String>,
    /// x/L from the first node.
    pub position: f64,
    /// Demand over strength: up to 1 it resists.
    pub utilization: f64,
    /// `[Vy, Vz]`.
    pub shear: [f64; 2],
    /// Torsion.
    pub torsion: f64,
    /// Tension that shear and torsion add to the longitudinal bars.
    pub longitudinal: f64,
    /// Shear along y and z that the section resists, each one alone, if the check asks for
    /// `shear_resisted`; `None` where nothing in it does.
    #[serde(default)]
    pub resisted: [Option<f64>; 2],
    /// What infills push, already in the forces.
    #[serde(default)]
    pub infills: Vec<InfillPart>,
}

/// Place of a member in one case: what the section has to resist there and what it does.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ConcreteStation {
    /// Case or combination.
    pub from: String,
    /// `maximum` or `minimum`, only in a combination with a spectrum.
    #[serde(default)]
    pub side: Option<String>,
    /// x/L from the first node.
    pub position: f64,
    /// `before` or `after`, where some bars start or end.
    #[serde(default)]
    pub beside: Option<String>,
    /// Demand over strength when the three forces grow together.
    #[serde(default)]
    pub utilization: Option<f64>,
    /// `[N, My, Mz]` compared.
    #[serde(default)]
    pub force: Option<[f64; 3]>,
    /// The same when only the moment grows.
    #[serde(default)]
    pub constant_axial: Option<ConstantAxial>,
    /// Moments resisted about y and about z with the axial force of the place, each one
    /// negative and positive; `None` where it does not resist one.
    #[serde(default)]
    pub moments: [[Option<f64>; 2]; 2],
    /// Shear and torsion.
    #[serde(default)]
    pub shear: Option<StationShear>,
    /// Bars under the forces of strength, if asked for and the section resists.
    #[serde(default)]
    pub bar_stress: Option<StationBars>,
    /// Least area of each group of bars, if asked for.
    #[serde(default)]
    pub required_steel: Vec<RequiredSteel>,
    /// What infills push, already in the forces.
    #[serde(default)]
    pub infills: Vec<InfillPart>,
}

/// Use of a section with its axial force fixed.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ConstantAxial {
    /// Moment over the resisted one; `None` when it does not resist the axial force.
    pub utilization: Option<f64>,
    /// What it resists then; none without moment.
    #[serde(default)]
    pub resisted: Option<ResistedForces>,
}

/// Shear of a [`ConcreteStation`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct StationShear {
    /// `[Vy, Vz]`.
    pub shear: [f64; 2],
    /// Torsion.
    pub torsion: f64,
    /// Tension that shear and torsion add to the longitudinal bars.
    pub longitudinal: f64,
    /// Shear resisted along y and z, each one alone; `None` where nothing does.
    pub resisted: [Option<f64>; 2],
    /// Share of the stirrups.
    #[serde(default)]
    pub stirrups: Option<f64>,
    /// Share of the struts.
    #[serde(default)]
    pub struts: Option<f64>,
    /// Share of the strength without stirrups.
    #[serde(default)]
    pub plain: Option<f64>,
}

/// Least and largest strain and stress of the bars of a [`ConcreteStation`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct StationBars {
    /// Positive in tension.
    pub strain: [f64; 2],
    /// Positive in tension.
    pub stress: [f64; 2],
}

/// Least area of a group of bars with which a section resists.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RequiredSteel {
    /// Position of the group in the section.
    pub group: usize,
    /// With the other groups as they are there; `None` if no area is enough.
    pub area: Option<f64>,
    /// The area that works there.
    pub provided: f64,
}

/// Moments of a hinge at an end of a row of members.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct HingeMoment {
    /// Case or combination.
    pub from: String,
    /// Member of the row.
    pub member: u32,
    /// 0 at the start of the row and 1 at its end.
    pub end: usize,
    /// Axial force.
    pub axial: f64,
    /// In the negative sense and in the positive one, with their sign.
    pub moments: [f64; 2],
}

/// Place of a row of members that uses most of its shear strength with a hinge at each end.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ConcreteCapacityShear {
    /// Row ID.
    pub id: String,
    /// Case or combination.
    pub from: String,
    /// Member of the row.
    pub member: u32,
    /// Section of the design.
    pub section: String,
    /// Position x/L in the member.
    pub position: f64,
    /// Distance between the hinges.
    pub length: f64,
    /// Moment of the hinge at the start and at the end, magnitudes.
    pub hinges: [f64; 2],
    /// Shear of the loads along the row alone, as if simply supported.
    pub loads: f64,
    /// Shear with the hinges.
    pub shear: f64,
    /// Torsion of the analysis there, if the row counts it.
    #[serde(default)]
    pub torsion: Option<f64>,
    /// Share of the stirrups.
    pub stirrups: f64,
    /// Share of the struts.
    pub struts: f64,
    /// Share of the strength without stirrups.
    pub plain: f64,
    /// The largest share: up to 1 it resists.
    pub utilization: f64,
    /// Every hinge of the row in every case, if it asks for `hinge_moments`.
    #[serde(default)]
    pub hinge_moments: Vec<HingeMoment>,
    /// What infills push, already in the forces.
    #[serde(default)]
    pub infills: Vec<InfillPart>,
}

/// Joint of columns and beams in one direction and back.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ConcreteJoint {
    /// Node ID.
    pub node: u32,
    /// Direction as given.
    pub toward: [f64; 3],
    /// Columns against beams; none if no beam bends that way.
    #[serde(default)]
    pub strength: Option<JointStrength>,
    /// Shear inside the joint, if its strength was given.
    #[serde(default)]
    pub shear: Option<JointShear>,
}

/// Bending strengths around a joint without reduction factors, where their ratio is least.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct JointStrength {
    /// Case or combination.
    pub from: String,
    /// Sum of the columns.
    pub columns: f64,
    /// Sum of the beams.
    pub beams: f64,
    /// Columns over beams.
    pub ratio: f64,
}

/// Largest horizontal shear of a joint with hinges in its beams.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct JointShear {
    /// Case or combination.
    pub from: String,
    /// Chords of the beams that push the joint.
    pub chords: f64,
    /// Shear of the columns, which relieves it.
    pub columns: f64,
    /// Chords less columns.
    pub shear: f64,
    /// Shear over strength: up to 1 it resists.
    pub utilization: f64,
}

/// Largest forces that nothing in a section resists.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Unresisted {
    /// `[Vy, Vz]`.
    pub shear: [f64; 2],
    /// Torsion.
    pub torsion: f64,
}

/// Largest stress of a material under service loads.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ServiceStress {
    /// Case or combination.
    pub from: String,
    /// `maximum` or `minimum`, only in a combination with a spectrum.
    #[serde(default)]
    pub side: Option<String>,
    /// x/L from the first node.
    pub position: f64,
    /// `[N, My, Mz]`.
    pub force: [f64; 3],
    /// Stress.
    pub stress: f64,
    /// Tendons that the section has there.
    #[serde(default)]
    pub tendons: Vec<SectionTendon>,
    /// What infills push, already in the forces.
    #[serde(default)]
    pub infills: Vec<InfillPart>,
}

/// Widest crack under service loads.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ServiceCrack {
    /// Case or combination.
    pub from: String,
    /// `maximum` or `minimum`, only in a combination with a spectrum.
    #[serde(default)]
    pub side: Option<String>,
    /// x/L from the first node.
    pub position: f64,
    /// `[N, My, Mz]`.
    pub force: [f64; 3],
    /// Width, a length.
    pub width: f64,
    /// Tendons that the section has there.
    #[serde(default)]
    pub tendons: Vec<SectionTendon>,
    /// What infills push, already in the forces.
    #[serde(default)]
    pub infills: Vec<InfillPart>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Extremes {
    field: Force,
    max: Extreme,
    min: Extreme,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Extreme {
    value: f64,
}

impl MemberResults {
    /// Minimum and maximum of a force along the member.
    pub fn range(&self, force: Force) -> Option<(f64, f64)> {
        self.extremes
            .iter()
            .find(|e| e.field == force)
            .map(|e| (e.min.value, e.max.value))
    }
}

/// Internal forces of a wall or slab element.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ShellResults {
    /// Shell identifier.
    pub id: u32,
    /// The center and then the corners, in node order.
    pub points: Vec<ShellPoint>,
    /// Only with a [`ReinforcedSection`](crate::ReinforcedSection): principal strains of the
    /// concrete, named `concrete`, and then the strains of each layer of bars.
    #[serde(default)]
    pub strains: Vec<StrainRange>,
}

/// Forces per width at a point of a shell.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ShellPoint {
    /// Natural coordinates, from -1 to 1.
    pub position: [f64; 2],
    /// `[Nx, Ny, Nxy, Mx, My, Mxy, Vx, Vy]`: force and moment per length.
    pub resultants: [f64; 8],
}

/// Vibration mode.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Mode {
    /// Period, s; none for a rigid motion.
    pub period: Option<f64>,
    /// Frequency, Hz.
    pub frequency_hz: f64,
    /// Shape normalized to unit modal mass, in the mass unit of the system.
    pub shape: Vec<NodeResults>,
    /// One entry per direction.
    pub participation: Vec<Participation>,
}

/// Participation of a mode in one direction.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Participation {
    /// Global direction.
    pub direction: [f64; 3],
    /// Effective mass.
    pub effective_mass: f64,
    /// Effective mass of this mode and the previous ones over the total.
    pub cumulative_mass_fraction: Option<f64>,
}

/// Buckling mode.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct BucklingMode {
    /// Factor on the reference case at which the structure buckles.
    #[serde(rename = "eigenvalue")]
    pub factor: f64,
    /// Shape, without a physical magnitude.
    pub shape: Vec<NodeResults>,
    /// The same shape inside the members, which can buckle between nodes that do not move.
    #[serde(default)]
    pub members: Vec<MemberShape>,
}

/// Shape of a member between its nodes.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MemberShape {
    /// Identifier of the member.
    pub id: u32,
    /// Interior sections, in order.
    pub points: Vec<ShapePoint>,
    /// [`ShapePoint::twist_rate`] at both ends of a member that warps.
    #[serde(default)]
    pub end_twist_rates: Option<[f64; 2]>,
}

/// Movement of an interior section.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct ShapePoint {
    /// Position x/L from the first end.
    pub position: f64,
    /// Global `[Ux, Uy, Uz, Rx, Ry, Rz]`.
    pub displacements: [f64; 6],
    /// Turn about the axis, from the first end to the second, per length of a member that warps.
    #[serde(default)]
    pub twist_rate: Option<f64>,
}

/// Static response of the mass outside the modes to `residual_acceleration`, with its sign.
/// The envelope adds its square to that of the modes together.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ResidualResponse {
    /// Nodes.
    pub nodes: Vec<NodeResults>,
    /// Base shear along the direction.
    pub base_shear: f64,
}

/// Greatest values of a response spectrum analysis. They have no sign, since the earthquake
/// reaches each of them in both senses, and they do not act together.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Envelope {
    /// Direction; none for the combination of all of them.
    pub direction: Option<[f64; 3]>,
    /// Base shear along the direction; in the combination, that of all the directions.
    pub base_shear: f64,
    /// What multiplied the spectrum to reach its minimum base shear, already in every value;
    /// 1 if it was not needed. Only in the directions that ask for a minimum.
    #[serde(default)]
    pub scale: Option<f64>,
    /// One per story, in the directions with an eccentricity.
    #[serde(default)]
    pub accidental_torsion: Vec<StoryTorsion>,
    /// What the mass outside the modes adds, in the directions with `residual_acceleration`.
    #[serde(default)]
    pub residual: Option<ResidualResponse>,
    /// Force on the ground along X, Y, and Z.
    #[serde(default)]
    pub base_force: [f64; 3],
    /// Nodes.
    pub nodes: Vec<NodeResults>,
    /// Members and springs. [`MemberResults::range`] goes from minus the greatest value to it.
    #[serde(default)]
    pub members: Vec<MemberResults>,
    /// Walls and slabs.
    #[serde(default)]
    pub shells: Vec<ShellResults>,
    /// Drifts and forces by story. [`DriftRange::min`] is the line that drifts least.
    #[serde(default)]
    pub stories: Vec<StoryResults>,
    /// Forces of the strips.
    #[serde(default)]
    pub strips: Vec<StripResults>,
    /// Ground under walls and slabs, one per bed.
    #[serde(default)]
    pub ground: Vec<GroundResults>,
    /// Ground along Winkler members, one per bed of `member_beds`.
    #[serde(default)]
    pub member_ground: Vec<MemberGround>,
}

impl Envelope {
    /// Finds a node.
    pub fn node(&self, id: u32) -> Option<&NodeResults> {
        find(&self.nodes, id, |n| n.id)
    }
    /// Finds a member or spring.
    pub fn member(&self, id: u32) -> Option<&MemberResults> {
        find(&self.members, id, |m| m.id)
    }
    /// Finds a wall or slab element.
    pub fn shell(&self, id: u32) -> Option<&ShellResults> {
        find(&self.shells, id, |s| s.id)
    }
    /// Finds a story.
    pub fn story(&self, id: &str) -> Option<&StoryResults> {
        self.stories.iter().find(|s| s.id == id)
    }
    /// Finds a strip.
    pub fn strip(&self, id: &str) -> Option<&StripResults> {
        self.strips.iter().find(|s| s.id == id)
    }
    /// Finds the ground of a bed.
    pub fn ground(&self, id: &str) -> Option<&GroundResults> {
        self.ground.iter().find(|g| g.id == id)
    }
    /// Finds the ground along the members of a bed.
    pub fn member_ground(&self, id: &str) -> Option<&MemberGround> {
        self.member_ground.iter().find(|g| g.id == id)
    }
}

/// Static loads together with the earthquake of a response spectrum, in both senses.
///
/// The values of [`Self::maximum`] do not act together, nor those of [`Self::minimum`]. For
/// the design of a section, [`Station::concurrent`] and [`StoryResults::concurrent`] have the
/// axial force and moments that do.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SeismicCombination {
    /// Identifier.
    pub id: String,
    /// What multiplies the envelope of all the directions.
    pub spectrum_factor: f64,
    /// Force on the ground.
    pub base_force: BaseForce,
    /// Greatest value of each response, with its sign.
    pub maximum: CaseResults,
    /// Least value of each response, with its sign.
    pub minimum: CaseResults,
}

/// Greatest and least force on the ground along X, Y, and Z.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct BaseForce {
    /// Greatest.
    pub maximum: [f64; 3],
    /// Least.
    pub minimum: [f64; 3],
}

/// Response in time to ground motions; the first step is t = 0.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct TimeHistory {
    /// Time between steps, s.
    pub time_step: f64,
    /// Periods of the modes that respond dynamically, s.
    pub periods: Vec<f64>,
    /// For each motion, share of the free mass that those modes represent.
    pub mass_fractions: Vec<Option<f64>>,
    /// Force on the ground in each step, global `[X, Y, Z]`.
    pub base_shear: Vec<[f64; 3]>,
    /// For each motion, the instant of its greatest base shear. With forces or an initial
    /// motion, also that of the greatest force on the ground along each global axis.
    pub peaks: Vec<HistoryPeak>,
    /// The requested nodes.
    pub nodes: Vec<NodeHistory>,
    /// The requested members and springs.
    pub members: Vec<MemberHistory>,
    /// Damping ratio of each mode, if the analysis has more than ground motions.
    #[serde(default)]
    pub damping_ratios: Vec<f64>,
    /// Parts of the initial strain and kinetic energy that the modes represent; `None` for
    /// one that is zero.
    #[serde(default)]
    pub initial_energy: Option<[Option<f64>; 2]>,
    /// Kinetic, strain, damped, and input energy in each step of a direct integration, force
    /// by length.
    #[serde(default)]
    pub energy: Vec<[f64; 4]>,
    /// Force of each damper of a direct integration.
    #[serde(default)]
    pub dampers: Vec<DamperHistory>,
    /// Iterations of all the steps of a nonlinear response.
    #[serde(default)]
    pub iterations: usize,
    /// Why a nonlinear response ends before the last step, if it does.
    #[serde(default)]
    pub stopped: Option<String>,
    /// Number of vectors of the fast nonlinear analysis.
    #[serde(default)]
    pub ritz_vectors: Option<usize>,
    /// Error of those vectors, measured against more of them. Above `ritz_tolerance`, or above
    /// 0.05 with `ritz_vectors`, there is a warning, `API-W-RITZ-VECTORS`.
    #[serde(default)]
    pub ritz_error: Option<RitzError>,
    /// The motion that the vectors leave out over that of the structure, as square roots of
    /// strain energy. It is not the error, which can be much greater.
    #[serde(default)]
    pub ritz_residual: Option<f64>,
    /// States in time of the hinges, isolators, and stories asked for.
    #[serde(default)]
    pub histories: Option<StateHistories>,
    /// Energy of each group in each step. Its work is part of the strain energy of
    /// [`Self::energy`], and its damped energy, of the damped one; what is left is of the parts
    /// without a group, with the Rayleigh and modal damping, which are of the whole structure.
    #[serde(default)]
    pub energy_groups: Vec<GroupEnergy>,
    /// Plastic work of every hinge in each step, force by length. It is part of the strain
    /// energy, and of the work of the group of its member. Empty without groups or hinges.
    #[serde(default)]
    pub hinge_energy: Vec<f64>,
}

/// Error of the fast nonlinear analysis: greatest difference in time against more vectors, over
/// the greatest value.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RitzError {
    /// Of any mass over the greatest of all, and of each requested node over its own.
    pub displacements: f64,
    /// The same for the absolute accelerations, along the axes that have mass.
    pub accelerations: f64,
    /// Along X and Y over the greatest of both, and along Z over the greatest of all.
    pub base_shear: f64,
    /// Number of vectors that it was measured against.
    pub reference: usize,
    /// Whether those are enough. If not, the error can be greater.
    pub settled: bool,
}

/// Resistance curve of a pushover analysis, from the end of gravity.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PushoverCurve {
    control: Control,
    /// Points of the curve.
    pub steps: Vec<PushoverPoint>,
    /// Why the curve ends before the last target, if it does.
    pub stopped: Option<String>,
    /// Resultant of the lateral pattern along X, Y, and Z for a factor of 1.
    #[serde(default)]
    pub unit_force: [f64; 3],
    /// Mode of a modal pattern, from 1.
    #[serde(default)]
    pub mode: Option<usize>,
    /// What the earthquake asks, if there is one.
    #[serde(default)]
    pub performance: Option<PerformancePoint>,
    /// The curve of each mode in a modal pushover; the rest is that of the greatest.
    #[serde(default)]
    pub modes: Vec<PushoverCurve>,
}

/// Displacement that an earthquake asks of the structure as one degree of freedom.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PerformancePoint {
    /// Mass of the oscillator.
    pub mass: f64,
    /// Participation factor of the shape of the pattern.
    pub participation: f64,
    /// Yield displacement of the bilinear curve of the oscillator.
    pub yield_displacement: f64,
    /// Its yield force.
    pub yield_force: f64,
    /// Its slope after yielding over the one before.
    pub hardening: f64,
    /// Its period, s.
    pub period: f64,
    /// Elastic spectral acceleration at that period.
    pub acceleration: f64,
    /// Elastic force over the yield one.
    pub strength_ratio: f64,
    /// Displacement of the oscillator.
    pub displacement: f64,
    /// It over the yield one.
    pub ductility: f64,
    /// Displacement of the control from the end of gravity, positive as it is pushed.
    pub control_displacement: f64,
    /// Resultant of the pattern there; at the end of the curve if it does not reach the point.
    pub force: f64,
    /// Whether the curve reaches the point; then the case `performance` has its results.
    pub within_curve: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Control {
    /// Empty when the control follows an angle.
    #[serde(default)]
    dof: String,
}

/// Point of a pushover curve.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PushoverPoint {
    /// Displacement of the control, along its DOF or its angle: length or rad.
    pub displacement: f64,
    /// Factor of the lateral case.
    pub load_factor: f64,
    /// Sum of the lateral pattern along the control: the base shear that it causes.
    pub lateral_force: f64,
}

/// Instant of the greatest base shear along a motion, without the static loads.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct HistoryPeak {
    /// Case of the results with every value at that instant; they act together.
    pub case: String,
    /// Time, s.
    pub time: f64,
    /// Direction of that force, if the analysis has more than ground motions.
    #[serde(default)]
    pub direction: Option<[f64; 3]>,
}

/// End forces of a member in each step, in the order of [`MemberResults::end_forces`].
/// The values of a step act together.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MemberHistory {
    /// Member or spring identifier.
    pub id: u32,
    /// End forces, local axes.
    #[serde(rename = "end_forces_local")]
    pub end_forces: Vec<Vec<f64>>,
}

/// Motion of a node in each step, global `[Ux, Uy, Uz, Rx, Ry, Rz]`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct NodeHistory {
    /// Node identifier.
    pub id: u32,
    /// Displacements relative to the ground: length and rad.
    pub displacements: Vec<[f64; 6]>,
    /// Absolute accelerations: length per s² and rad/s².
    pub accelerations: Vec<[f64; 6]>,
    /// Velocities relative to the ground, if the analysis has more than ground motions.
    #[serde(default)]
    pub velocities: Vec<[f64; 6]>,
    /// What the displacements are made of, if the analysis only has ground motions, modes,
    /// and one damping ratio.
    #[serde(default)]
    pub parts: Option<HistoryParts>,
}

/// What the displacement of a node, global `[Ux, Uy, Uz]`, is made of:
/// `constant + Σ_d (Σ_j modes[d][j] D(t) − rest[d] a(t))`, with `a` the motion `d` and `D`
/// the displacement under it of an oscillator with the period of the mode `j`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct HistoryParts {
    /// For each motion and mode, participation factor times shape.
    pub modes: Vec<Vec<[f64; 3]>>,
    /// For each motion, static displacement of the mass outside the modes under a unit
    /// acceleration, s².
    pub rest: Vec<[f64; 3]>,
    /// Displacement of the static loads: length.
    pub constant: [f64; 3],
}

impl TimeHistory {
    /// Finds a requested node.
    pub fn node(&self, id: u32) -> Option<&NodeHistory> {
        self.nodes.iter().find(|n| n.id == id)
    }
    /// Finds a requested member or spring.
    pub fn member(&self, id: u32) -> Option<&MemberHistory> {
        self.members.iter().find(|m| m.id == id)
    }
}

// The engine writes ascending ids; the scan covers any other order.
fn find<T>(items: &[T], id: u32, key: fn(&T) -> u32) -> Option<&T> {
    match items.binary_search_by_key(&id, key) {
        Ok(found) => items.get(found),
        Err(_) => items.iter().find(|item| key(item) == id),
    }
}

impl CaseResults {
    /// Finds a node.
    pub fn node(&self, id: u32) -> Option<&NodeResults> {
        find(&self.nodes, id, |n| n.id)
    }
    /// Finds a member or spring.
    pub fn member(&self, id: u32) -> Option<&MemberResults> {
        find(&self.members, id, |m| m.id)
    }
    /// Finds a wall or slab element.
    pub fn shell(&self, id: u32) -> Option<&ShellResults> {
        find(&self.shells, id, |s| s.id)
    }
    /// Finds a story.
    pub fn story(&self, id: &str) -> Option<&StoryResults> {
        self.stories.iter().find(|s| s.id == id)
    }
    /// Finds a strip.
    pub fn strip(&self, id: &str) -> Option<&StripResults> {
        self.strips.iter().find(|s| s.id == id)
    }
    /// Finds the ground of a bed.
    pub fn ground(&self, id: &str) -> Option<&GroundResults> {
        self.ground.iter().find(|g| g.id == id)
    }
    /// Finds the ground along the members of a bed.
    pub fn member_ground(&self, id: &str) -> Option<&MemberGround> {
        self.member_ground.iter().find(|g| g.id == id)
    }
}

/// Units to convert the SI values of the engine.
struct Scale {
    length: UnitExpression,
    force: UnitExpression,
    moment: UnitExpression,
    per_length: UnitExpression,
    stress: UnitExpression,
    area: UnitExpression,
    mass: UnitExpression,
}

impl Scale {
    fn stone_columns(&self, grid: &mut StoneColumns) {
        for value in [&mut grid.settlement, &mut grid.untreated] {
            *value = self.length.from_si(*value);
        }
        for layer in &mut grid.layers {
            layer.cohesion = self.stress.from_si(layer.cohesion);
            for value in [&mut layer.settlement, &mut layer.untreated] {
                *value = self.length.from_si(*value);
            }
        }
        if let Some(b) = &mut grid.bulging {
            for value in [&mut b.column, &mut b.soil, &mut b.load] {
                *value = self.stress.from_si(*value);
            }
        }
    }

    fn rigid_inclusions(&self, grid: &mut RigidInclusions) {
        let own = [
            &mut grid.settlement,
            &mut grid.untreated,
            &mut grid.head,
            &mut grid.soil,
        ];
        for value in own.into_iter().chain(&mut grid.neutral_plane) {
            *value = self.length.from_si(*value);
        }
        for value in [
            &mut grid.head_stress,
            &mut grid.head_limit,
            &mut grid.largest_stress,
            &mut grid.toe_stress,
        ] {
            *value = self.stress.from_si(*value);
        }
        for value in [&mut grid.largest_force, &mut grid.resistance] {
            *value = self.force.from_si(*value);
        }
        for s in &mut grid.stations {
            for value in [&mut s.depth, &mut s.inclusion, &mut s.soil] {
                *value = self.length.from_si(*value);
            }
            s.force = self.force.from_si(s.force);
            s.stress = self.stress.from_si(s.stress);
        }
    }

    fn pushover(&self, curve: &mut PushoverCurve) {
        let turns = curve.control.dof.starts_with('R');
        for point in &mut curve.steps {
            if !turns {
                point.displacement = self.length.from_si(point.displacement);
            }
            point.lateral_force = self.action(turns).from_si(point.lateral_force);
        }
        for force in &mut curve.unit_force {
            *force = self.force.from_si(*force);
        }
        if let Some(p) = &mut curve.performance {
            p.mass = self.mass.from_si(p.mass);
            for force in [&mut p.yield_force, &mut p.force] {
                *force = self.force.from_si(*force);
            }
            // The control of a performance point is a translation.
            for length in [
                &mut p.yield_displacement,
                &mut p.displacement,
                &mut p.control_displacement,
                &mut p.acceleration,
            ] {
                *length = self.length.from_si(*length);
            }
        }
        curve.modes.iter_mut().for_each(|c| self.pushover(c));
    }
}

fn six(values: &mut [f64; 6], first: UnitExpression, last: UnitExpression) {
    for (i, value) in values.iter_mut().enumerate() {
        *value = if i < 3 { first } else { last }.from_si(*value);
    }
}

impl Scale {
    fn new(units: UnitSystem) -> Self {
        Self {
            length: units.unit(Dimension::LENGTH),
            force: units.unit(Dimension::FORCE),
            moment: units.unit(Dimension::MOMENT),
            per_length: units.unit(Dimension::FORCE_PER_LENGTH),
            stress: units.unit(Dimension::STRESS),
            area: units.unit(Dimension::AREA),
            mass: units.unit(Dimension::MASS),
        }
    }

    /// What a [`Footing`] and each of its cases have.
    fn footing_checks(
        &self,
        pressure: &mut Option<FootingPressure>,
        overturning: &mut Option<FootingCheck>,
        forces: [&mut Option<FootingCheck>; 2],
        bearing: &mut [FootingBearing],
        settlement: &mut Option<FootingSettlement>,
        distortion: &mut Option<FootingDistortion>,
    ) {
        if let Some(p) = pressure {
            p.pressure = self.stress.from_si(p.pressure);
            p.point = p.point.map(|v| self.length.from_si(v));
        }
        if let Some(c) = overturning {
            c.demand = self.moment.from_si(c.demand);
            c.resisted = self.moment.from_si(c.resisted);
        }
        for c in forces.into_iter().flatten() {
            c.demand = self.force.from_si(c.demand);
            c.resisted = self.force.from_si(c.resisted);
        }
        for b in bearing {
            b.pressure = self.stress.from_si(b.pressure);
            b.area = self.length.from_si(self.length.from_si(b.area));
            b.demand = self.force.from_si(b.demand);
            b.resisted = self.force.from_si(b.resisted);
        }
        if let Some(s) = settlement {
            s.pressure = self.stress.from_si(s.pressure);
            for value in [&mut s.immediate, &mut s.consolidation, &mut s.total] {
                *value = self.length.from_si(*value);
            }
        }
        if let Some(d) = distortion {
            d.settlement = self.length.from_si(d.settlement);
            d.distance = self.length.from_si(d.distance);
        }
    }

    fn footing_case(&self, case: &mut FootingCase) {
        self.footing_checks(
            &mut case.pressure,
            &mut case.overturning,
            [&mut case.sliding, &mut case.uplift],
            &mut case.bearing,
            &mut case.settlement,
            &mut case.distortion,
        );
        let place = |p: [f64; 2]| p.map(|v| self.length.from_si(v));
        case.vertical = case.vertical.map(|v| self.force.from_si(v));
        case.horizontal = case.horizontal.map(|h| h.map(|v| self.force.from_si(v)));
        case.resultant = case.resultant.map(place);
        case.plane = case
            .plane
            .map(|[a, b, c]| [self.stress.from_si(a), self.gradient(b), self.gradient(c)]);
        for corner in &mut case.corners {
            corner.point = place(corner.point);
            corner.pressure = self.stress.from_si(corner.pressure);
        }
        for point in &mut case.contact_polygon {
            *point = place(*point);
        }
        for e in &mut case.edges {
            e.edge = e.edge.map(place);
            e.demand = self.moment.from_si(e.demand);
            e.resisted = self.moment.from_si(e.resisted);
        }
    }

    fn footing(&self, footing: &mut Footing) {
        self.footing_checks(
            &mut footing.pressure,
            &mut footing.overturning,
            [&mut footing.sliding, &mut footing.uplift],
            &mut footing.bearing,
            &mut footing.settlement,
            &mut footing.distortion,
        );
        for case in &mut footing.cases {
            self.footing_case(case);
        }
        for p in &mut footing.pullout {
            p.demand = self.force.from_si(p.demand);
            p.resisted = self.force.from_si(p.resisted);
        }
        if let Some(springs) = &mut footing.springs {
            Self::convert(self.length, &mut springs.at);
            for spring in &mut springs.springs {
                let turns = matches!(spring.dof, Dof::Rx | Dof::Ry | Dof::Rz);
                let unit = if turns { self.moment } else { self.per_length };
                spring.k = unit.from_si(spring.k);
            }
        }
        let per_force = self.force.from_si(1.0);
        for f in &mut footing.flexibility {
            for value in &mut f.settlements {
                *value = self.length.from_si(*value) / per_force;
            }
        }
    }

    /// What a [`ConcreteFooting`] and each of its cases have.
    fn footing_strength(
        &self,
        (bending, shear): (&mut [FootingBending], &mut [FootingShear]),
        punching: &mut [FootingPunching],
        stresses: [&mut Option<FootingStress>; 2],
        crack: &mut Option<FootingCrack>,
    ) {
        // A moment per length is a force.
        for b in bending {
            b.moment = self.force.from_si(b.moment);
            b.tension = self.per_length.from_si(b.tension);
            b.at = b.at.map(|v| self.length.from_si(v));
            b.resisted = b.resisted.map(|v| self.force.from_si(v));
        }
        for s in shear {
            s.force = self.per_length.from_si(s.force);
            s.at = s.at.map(|v| self.length.from_si(v));
            s.resisted = s.resisted.map(|v| self.per_length.from_si(v));
        }
        for p in punching {
            for value in [&mut p.distance, &mut p.length]
                .into_iter()
                .chain(&mut p.point)
            {
                *value = self.length.from_si(*value);
            }
            p.shear = self.force.from_si(p.shear);
            p.moments = p.moments.map(|v| self.moment.from_si(v));
            p.stress = self.stress.from_si(p.stress);
            p.resisted = self.stress.from_si(p.resisted);
        }
        for s in stresses.into_iter().flatten() {
            s.stress = self.stress.from_si(s.stress);
            s.moment = self.force.from_si(s.moment);
            s.at = s.at.map(|v| self.length.from_si(v));
        }
        if let Some(c) = crack {
            c.width = self.length.from_si(c.width);
            c.moment = self.force.from_si(c.moment);
            c.at = c.at.map(|v| self.length.from_si(v));
        }
    }

    fn concrete_footing(&self, footing: &mut ConcreteFooting) {
        self.footing_strength(
            (&mut footing.bending, &mut footing.shear),
            &mut footing.punching,
            [&mut footing.concrete_stress, &mut footing.steel_stress],
            &mut footing.crack_width,
        );
        for case in &mut footing.cases {
            self.footing_strength(
                (&mut case.bending, &mut case.shear),
                &mut case.punching,
                [&mut case.concrete_stress, &mut case.steel_stress],
                &mut case.crack_width,
            );
        }
        let pair = |unit: UnitExpression, v: [f64; 2]| v.map(|v| unit.from_si(v));
        for cut in &mut footing.cuts {
            cut.at = self.length.from_si(cut.at);
            for c in &mut cut.cases {
                c.moment = pair(self.force, c.moment);
                c.shear = pair(self.per_length, c.shear);
            }
        }
        for s in footing
            .force_diagrams
            .iter_mut()
            .flat_map(|d| &mut d.stations)
        {
            s.at = self.length.from_si(s.at);
            s.moment = pair(self.force, s.moment);
            s.shear = pair(self.per_length, s.shear);
        }
        self.chosen(&mut footing.chosen.along);
        self.chosen(&mut footing.chosen.across);
    }

    fn retaining_wall(&self, wall: &mut RetainingWall) {
        for case in &mut wall.cases {
            for force in [&mut case.vertical, &mut case.horizontal, &mut case.passive] {
                *force = self.per_length.from_si(*force);
            }
            case.from_toe = case.from_toe.map(|v| self.length.from_si(v));
            case.pressures = case.pressures.map(|p| p.map(|v| self.stress.from_si(v)));
        }
        if let Some(p) = &mut wall.pressure {
            p.pressure = self.stress.from_si(p.pressure);
            p.from_toe = self.length.from_si(p.from_toe);
        }
        // A moment per length is a force.
        for (check, unit) in [
            (&mut wall.overturning, self.force),
            (&mut wall.sliding, self.per_length),
            (&mut wall.uplift, self.per_length),
        ] {
            if let Some(c) = check {
                c.demand = unit.from_si(c.demand);
                c.resisted = unit.from_si(c.resisted);
            }
        }
        for b in &mut wall.bearing {
            b.pressure = self.stress.from_si(b.pressure);
            b.area = self.length.from_si(b.area);
            b.demand = self.per_length.from_si(b.demand);
            b.resisted = self.per_length.from_si(b.resisted);
        }
        if let Some(b) = &mut wall.breakdown {
            self.breakdown(b);
        }
        for joint in &mut wall.joints {
            joint.height = self.length.from_si(joint.height);
            joint.thickness = self.length.from_si(joint.thickness);
            if let Some(e) = &mut joint.eccentricity {
                e.eccentricity = self.length.from_si(e.eccentricity);
                e.length = self.length.from_si(e.length);
            }
            for s in [&mut joint.compression, &mut joint.tension]
                .into_iter()
                .flatten()
            {
                s.stress = self.stress.from_si(s.stress);
                s.resisted = s.resisted.map(|v| self.stress.from_si(v));
            }
            if let Some(c) = &mut joint.shear {
                c.demand = self.per_length.from_si(c.demand);
                c.resisted = self.per_length.from_si(c.resisted);
            }
        }
        if let Some(r) = &mut wall.reinforcement {
            for l in &mut r.layers {
                for v in [
                    &mut l.depth,
                    &mut l.spacing,
                    &mut l.active_length,
                    &mut l.embedded_length,
                ] {
                    *v = self.length.from_si(*v);
                }
                for c in [&mut l.tension, &mut l.connection, &mut l.pullout]
                    .into_iter()
                    .flatten()
                {
                    c.demand = self.per_length.from_si(c.demand);
                    c.resisted = self.per_length.from_si(c.resisted);
                }
            }
            if let Some(b) = &mut r.base {
                b.pressure = self.stress.from_si(b.pressure);
                b.width = self.length.from_si(b.width);
            }
        }
        if let Some(c) = &mut wall.counterforts {
            for m in c.stem.iter_mut().chain(&mut c.heel) {
                m.moment = self.force.from_si(m.moment);
                m.height = m.height.map(|v| self.length.from_si(v));
                m.from_stem = m.from_stem.map(|v| self.length.from_si(v));
            }
            for s in &mut c.sections {
                s.height = self.length.from_si(s.height);
                s.depth = self.length.from_si(s.depth);
                s.moment = self.moment.from_si(s.moment);
                s.shear = self.force.from_si(s.shear);
                s.compression = self.force.from_si(s.compression);
                s.pull = self.per_length.from_si(s.pull);
            }
            if let Some(p) = &mut c.heel_pull {
                p.pull = self.per_length.from_si(p.pull);
                p.from_stem = self.length.from_si(p.from_stem);
            }
        }
        self.wall_parts(&mut wall.concrete);
    }

    fn propped_wall(&self, wall: &mut ProppedWall) {
        for case in &mut wall.cases {
            for s in &mut case.supports {
                s.depth = self.length.from_si(s.depth);
                s.reaction = self.per_length.from_si(s.reaction);
                s.along = self.per_length.from_si(s.along);
            }
            case.foot.horizontal = self.per_length.from_si(case.foot.horizontal);
            case.foot.vertical = self.per_length.from_si(case.foot.vertical);
            case.foot.moment = self.force.from_si(case.foot.moment);
            for s in &mut case.spans {
                for m in [&mut s.back, &mut s.front] {
                    m.moment = self.force.from_si(m.moment);
                    m.depth = self.length.from_si(m.depth);
                }
                s.shear.force = self.per_length.from_si(s.shear.force);
                for depth in [&mut s.top, &mut s.bottom, &mut s.shear.depth] {
                    *depth = self.length.from_si(*depth);
                }
            }
            if let Some(f) = &mut case.footing {
                f.vertical = self.per_length.from_si(f.vertical);
                f.from_front = f.from_front.map(|v| self.length.from_si(v));
                f.pressures = f.pressures.map(|p| p.map(|v| self.stress.from_si(v)));
            }
        }
        if let Some(p) = &mut wall.pressure {
            p.pressure = self.stress.from_si(p.pressure);
            p.from_front = self.length.from_si(p.from_front);
        }
        if let Some(c) = &mut wall.sliding {
            c.demand = self.per_length.from_si(c.demand);
            c.resisted = self.per_length.from_si(c.resisted);
        }
        self.wall_parts(&mut wall.concrete);
    }

    fn wall_parts(&self, parts: &mut [RetainingPart]) {
        for part in parts {
            part.height = part.height.map(|v| self.length.from_si(v));
            part.depth = part.depth.map(|v| self.length.from_si(v));
            self.per_metre(
                &mut part.bending,
                &mut part.shear,
                [&mut part.concrete_stress, &mut part.steel_stress],
                &mut part.crack_width,
            );
            self.chosen(&mut part.chosen);
        }
    }

    fn breakdown(&self, found: &mut RetainingBreakdown) {
        let (load, moment) = (self.per_length, self.force);
        for a in &mut found.base {
            Self::each(load, [&mut a.vertical, &mut a.horizontal]);
            Self::each(moment, [&mut a.restoring, &mut a.overturning]);
        }
        for a in &mut found.stem {
            Self::each(load, [&mut a.compression, &mut a.shear]);
            Self::each(moment, [&mut a.moment]);
        }
        for a in found.toe.iter_mut().chain(&mut found.heel) {
            Self::each(load, [&mut a.force]);
            Self::each(moment, [&mut a.moment]);
        }
        for face in [&mut found.pressures.plane, &mut found.pressures.stem] {
            Self::each(self.length, [&mut face.crack_depth]);
            for s in face.actions.iter_mut().flat_map(|a| &mut a.segments) {
                Self::each(self.length, [&mut s.top, &mut s.bottom]);
                Self::each(self.stress, [&mut s.at_top, &mut s.at_bottom]);
            }
        }
        for case in &mut found.cases {
            let stem = &mut case.stem;
            Self::each(
                load,
                [
                    &mut case.vertical,
                    &mut case.horizontal,
                    &mut stem.compression,
                    &mut stem.shear,
                ],
            );
            Self::each(moment, [&mut case.moment, &mut stem.moment]);
            for tip in [&mut case.overturning.toe, &mut case.overturning.heel] {
                Self::each(moment, [&mut tip.demand, &mut tip.resisting]);
            }
            case.plane = case
                .plane
                .map(|[a, b]| [self.stress.from_si(a), self.gradient(b)]);
            for slab in [&mut case.toe, &mut case.heel].into_iter().flatten() {
                Self::each(load, [&mut slab.contact.force, &mut slab.total.force]);
                let moments = [
                    &mut slab.contact.moment,
                    &mut slab.key_moment,
                    &mut slab.total.moment,
                ];
                Self::each(moment, moments);
            }
            for s in &mut case.stem_stations {
                Self::each(self.length, [&mut s.height]);
                Self::each(load, [&mut s.compression, &mut s.shear]);
                Self::each(moment, [&mut s.moment]);
            }
            for s in case.toe_stations.iter_mut().chain(&mut case.heel_stations) {
                Self::each(self.length, [&mut s.from_face]);
                Self::each(load, [&mut s.force]);
                Self::each(moment, [&mut s.moment]);
            }
        }
    }

    fn each<const K: usize>(unit: UnitExpression, values: [&mut f64; K]) {
        for value in values {
            *value = unit.from_si(*value);
        }
    }

    /// Stress per length.
    fn gradient(&self, value: f64) -> f64 {
        self.stress.from_si(value) / self.length.from_si(1.0)
    }

    /// Section of a wall or a cap. A moment per length is a force.
    fn per_metre(
        &self,
        bending: &mut [RetainingBending],
        shear: &mut Option<RetainingShear>,
        stresses: [&mut Option<RetainingStress>; 2],
        crack: &mut Option<RetainingCrack>,
    ) {
        for b in bending {
            b.moment = self.force.from_si(b.moment);
            b.axial = self.per_length.from_si(b.axial);
            b.tension = self.per_length.from_si(b.tension);
            b.resisted = b.resisted.map(|v| self.force.from_si(v));
        }
        if let Some(s) = shear {
            s.force = self.per_length.from_si(s.force);
            s.resisted = s.resisted.map(|v| self.per_length.from_si(v));
        }
        for s in stresses.into_iter().flatten() {
            s.stress = self.stress.from_si(s.stress);
            s.moment = self.force.from_si(s.moment);
            s.axial = self.per_length.from_si(s.axial);
        }
        if let Some(c) = crack {
            c.width = self.length.from_si(c.width);
            c.moment = self.force.from_si(c.moment);
            c.axial = self.per_length.from_si(c.axial);
        }
    }

    fn group_concrete(&self, concrete: &mut GroupConcrete) {
        for p in &mut concrete.piles {
            self.bending(&mut p.strength);
            self.sheared(
                [&mut p.stirrups, &mut p.struts, &mut p.plain],
                &mut p.unresisted,
            );
            self.stressed(&mut p.concrete_stress);
            self.stressed(&mut p.steel_stress);
            self.walled(&mut p.wall_stress);
            self.cracked(&mut p.crack_width);
            self.chosen(&mut p.chosen);
        }
        for c in &mut concrete.cuts {
            self.per_metre(
                &mut c.bending,
                &mut c.shear,
                [&mut c.concrete_stress, &mut c.steel_stress],
                &mut c.crack_width,
            );
            self.chosen(&mut c.chosen);
        }
        for p in &mut concrete.punching {
            for value in [&mut p.distance, &mut p.length]
                .into_iter()
                .chain(&mut p.point)
            {
                *value = self.length.from_si(*value);
            }
            p.shear = self.force.from_si(p.shear);
            p.moments = p.moments.map(|v| self.moment.from_si(v));
            p.stress = self.stress.from_si(p.stress);
            p.resisted = self.stress.from_si(p.resisted);
        }
        for s in concrete.struts.iter_mut().chain(&mut concrete.nodes) {
            s.demand = s.demand.map(|v| self.stress.from_si(v));
            s.resisted = self.stress.from_si(s.resisted);
        }
        for t in concrete.ties.iter_mut().chain(&mut concrete.anchorages) {
            t.demand = self.force.from_si(t.demand);
            t.resisted = self.force.from_si(t.resisted);
        }
    }

    fn convert<const N: usize>(unit: UnitExpression, values: &mut [f64; N]) {
        for value in values {
            *value = unit.from_si(*value);
        }
    }

    fn cable_network(&self, net: &mut CableNetwork) {
        if let Some(form) = &mut net.form {
            for node in &mut form.nodes {
                Self::convert(self.length, &mut node.position);
            }
            for m in &mut form.members {
                m.length = self.length.from_si(m.length);
                m.force = self.force.from_si(m.force);
                m.force_density = m.force_density.map(|v| self.per_length.from_si(v));
                m.unstressed_length = m.unstressed_length.map(|v| self.length.from_si(v));
            }
        }
        for case in &mut net.cases {
            self.cable_path(&mut case.points, &mut case.critical);
            for branch in &mut case.branches {
                self.cable_path(&mut branch.points, &mut branch.critical);
            }
        }
        for m in &mut net.members {
            for peak in [&mut m.tension, &mut m.compression].into_iter().flatten() {
                peak.force = self.force.from_si(peak.force);
            }
        }
    }

    fn cable_path(&self, points: &mut [CablePoint], critical: &mut [CableCritical]) {
        for point in points {
            for node in &mut point.nodes {
                Self::convert(self.length, &mut node.displacement);
                if let Some(reaction) = &mut node.reaction {
                    Self::convert(self.force, reaction);
                }
            }
            for m in &mut point.members {
                Self::convert(self.force, &mut m.forces);
                m.sag = m.sag.map(|v| self.length.from_si(v));
            }
        }
        for node in critical.iter_mut().flat_map(|c| &mut c.nodes) {
            Self::convert(self.length, &mut node.displacement);
        }
    }

    fn power_line(&self, line: &mut PowerLine) {
        for s in &mut line.sections {
            s.ruling_span = self.length.from_si(s.ruling_span);
            s.tension = self.force.from_si(s.tension);
            for length in &mut s.unstressed_lengths {
                *length = self.length.from_si(*length);
            }
        }
        for state in &mut line.states {
            for s in &mut state.spans {
                s.tension = self.force.from_si(s.tension);
                Self::convert(self.force, &mut s.support_tensions);
                for length in [&mut s.sag, &mut s.length] {
                    *length = self.length.from_si(*length);
                }
                for point in s.points.iter_mut().chain([&mut s.lowest]) {
                    Self::convert(self.length, point);
                }
            }
            for t in &mut state.towers {
                Self::convert(self.force, &mut t.force);
                Self::convert(self.length, &mut t.clamp);
            }
        }
        if let Some(worst) = &mut line.worst_tension {
            worst.tension = self.force.from_si(worst.tension);
        }
        if let Some(worst) = &mut line.worst_sag {
            worst.sag = self.length.from_si(worst.sag);
        }
    }

    /// A length to some power.
    fn power(&self, value: f64, exponent: i32) -> f64 {
        (0..exponent).fold(value, |v, _| self.length.from_si(v))
    }

    fn steel_profile(&self, p: &mut SteelProfile) {
        p.area = self.area.from_si(p.area);
        let lengths = [&mut p.centroid, &mut p.shear_center, &mut p.monosymmetry];
        for value in lengths.into_iter().chain(&mut p.walls).flatten() {
            *value = self.length.from_si(*value);
        }
        let seconds = [&mut p.iy, &mut p.iz, &mut p.iyz, &mut p.torsion];
        for value in seconds.into_iter().chain(&mut p.principal) {
            *value = self.power(*value, 4);
        }
        p.warping = self.power(p.warping, 6);
        let moduli = p.elastic_moduli.iter_mut().flatten();
        for value in moduli.chain(&mut p.plastic_moduli) {
            *value = self.power(*value, 3);
        }
        if let Some(areas) = &mut p.elastic_shear_areas {
            for value in areas.along.iter_mut().chain(&mut areas.principal) {
                *value = self.area.from_si(*value);
            }
        }
    }

    fn steel_member(&self, m: &mut SteelMember) {
        for c in &mut m.checks {
            for (k, value) in c.force.iter_mut().enumerate() {
                *value = if k < 3 { self.force } else { self.moment }.from_si(*value);
            }
            let unit = match c.check.as_str() {
                "bending_strong" | "bending_weak" | "torsion" => self.moment,
                _ => self.force,
            };
            c.demand = c.demand.map(|v| unit.from_si(v));
            c.resisted = c.resisted.map(|v| unit.from_si(v));
        }
        for s in &mut m.spans {
            let forces = [&mut s.compression].into_iter().chain(&mut s.shear);
            for value in forces.chain(&mut s.critical_forces).flatten() {
                *value = self.force.from_si(*value);
            }
            s.tension = self.force.from_si(s.tension);
            let moments = [&mut s.torsion].into_iter().chain(&mut s.bending_strong);
            let moments = moments.chain(&mut s.bending_weak);
            for value in moments.chain(&mut s.critical_moments).flatten() {
                *value = self.moment.from_si(*value);
            }
        }
    }

    fn slope_displacements(&self, all: &mut [SlopeDisplacement]) {
        for d in all {
            for v in [&mut d.displacement, &mut d.peak_velocity] {
                *v = self.length.from_si(*v);
            }
        }
    }

    fn slope(&self, slope: &mut Slope) {
        let length = |v: f64| self.length.from_si(v);
        for s in &mut slope.solutions {
            s.ends = s.ends.map(|ends| ends.map(|p| p.map(length)));
            s.depth = s.depth.map(length);
            s.center = s.center.map(|p| p.map(length));
            s.radius = s.radius.map(length);
            for p in &mut s.points {
                *p = p.map(length);
            }
            for d in &mut s.doubts {
                d.range = d.range.map(length);
            }
            self.slope_displacements(&mut s.displacements);
            for a in &mut s.anchors {
                a.force = self.per_length.from_si(a.force);
                a.beyond = length(a.beyond);
            }
            for slice in &mut s.slices {
                slice.ends = slice.ends.map(length);
                slice.length = length(slice.length);
                slice.thrust = slice.thrust.map(length);
                for v in [&mut slice.normal, &mut slice.pore, &mut slice.shear] {
                    *v = self.per_length.from_si(*v);
                }
                for v in [&mut slice.side_normal, &mut slice.side_shear] {
                    *v = v.map(|v| self.per_length.from_si(v));
                }
            }
        }
    }

    fn liquefaction(&self, profile: &mut LiquefactionProfile) {
        for result in &mut profile.results {
            result.settlement = self.length.from_si(result.settlement);
            for layer in &mut result.layers {
                layer.depth = layer.depth.map(|v| self.length.from_si(v));
                for v in [&mut layer.total_stress, &mut layer.effective_stress] {
                    *v = v.map(|v| self.stress.from_si(v));
                }
            }
        }
    }

    fn sheet_wall(&self, wall: &mut SheetWall) {
        // A moment per length is a force.
        let (length, line) = (
            |v: &mut f64| *v = self.length.from_si(*v),
            |v: &mut f64| *v = self.per_length.from_si(*v),
        );
        let (moment, stress) = (
            |v: &mut f64| *v = self.force.from_si(*v),
            |v: &mut f64| *v = self.stress.from_si(*v),
        );
        for e in &mut wall.equilibrium {
            e.toe.iter_mut().chain(&mut e.embedment).for_each(length);
            let forces = e.support_force.iter_mut().chain(&mut e.toe_force);
            forces.for_each(line);
            let sections = e.largest_moment.iter_mut().chain(&mut e.largest_shear);
            for s in sections.chain(&mut e.stations) {
                length(&mut s.depth);
                line(&mut s.shear);
                moment(&mut s.moment);
            }
            for p in &mut e.pressure {
                [&mut p.top, &mut p.bottom].into_iter().for_each(length);
                let ends = [&mut p.at_top, &mut p.at_bottom];
                ends.into_iter().for_each(stress);
            }
        }
        for g in &mut wall.governing {
            length(&mut g.embedment);
            moment(&mut g.moment);
            line(&mut g.shear);
            g.support_force.iter_mut().for_each(line);
        }
        for stage in &mut wall.stages {
            for p in &mut stage.points {
                [&mut p.depth, &mut p.deflection]
                    .into_iter()
                    .for_each(length);
                line(&mut p.shear);
                moment(&mut p.moment);
            }
            stage.supports.iter_mut().for_each(|s| line(&mut s.force));
            for s in &mut stage.soil {
                length(&mut s.depth);
                [&mut s.behind, &mut s.front].into_iter().for_each(stress);
            }
        }
        if let Some(p) = &mut wall.peaks {
            let lengths = [
                &mut p.deflection,
                &mut p.deflection_depth,
                &mut p.moment_depth,
                &mut p.shear_depth,
            ];
            lengths.into_iter().for_each(length);
            moment(&mut p.moment);
            line(&mut p.shear);
            p.supports.iter_mut().for_each(|s| line(&mut s.force));
        }
    }

    /// Seconds in every system: an acceleration scales as a length.
    fn site_column(&self, column: &mut SiteColumn) {
        let length = |v: &mut f64| *v = self.length.from_si(*v);
        for motion in &mut column.records {
            let peaks = motion.surface_acceleration.iter_mut();
            peaks.chain(&mut motion.rock_acceleration).for_each(length);
            motion.accelerations.iter_mut().for_each(length);
            for layer in &mut motion.layers {
                length(&mut layer.acceleration);
                for v in [&mut layer.stress, &mut layer.modulus] {
                    *v = self.stress.from_si(*v);
                }
            }
        }
        if let Some(largest) = &mut column.largest {
            length(&mut largest.surface_acceleration);
        }
    }

    fn pile_use(&self, used: &mut Option<PileUse>) {
        if let Some(u) = used {
            u.demand = self.force.from_si(u.demand);
            u.resisted = u.resisted.map(|v| self.force.from_si(v));
        }
    }

    fn pile(&self, pile: &mut Pile) {
        let (force, length, moment) = (self.force, self.length, self.moment);
        for c in &mut pile.capacities {
            for value in [&mut c.shaft, &mut c.toe, &mut c.weight, &mut c.compression] {
                *value = force.from_si(*value);
            }
            c.shaft_in_tension = c.shaft_in_tension.map(|v| force.from_si(v));
            c.tension = c.tension.map(|v| force.from_si(v));
            for f in &mut c.friction {
                f.depths = f.depths.map(|v| length.from_si(v));
                f.resistance = f.resistance.map(|v| self.stress.from_si(v));
            }
            self.pile_use(&mut c.in_compression);
            self.pile_use(&mut c.in_tension);
        }
        for p in pile.neutral_planes.iter_mut().flat_map(|p| &mut p.state) {
            p.depth = length.from_si(p.depth);
            for value in [&mut p.drag_force, &mut p.largest_force, &mut p.toe_force] {
                *value = force.from_si(*value);
            }
        }
        for s in pile.settlements.iter_mut().flat_map(|s| &mut s.state) {
            for value in [
                &mut s.settlement,
                &mut s.toe_settlement,
                &mut s.largest_force_depth,
            ] {
                *value = length.from_si(*value);
            }
            s.neutral_plane = s.neutral_plane.map(|v| length.from_si(v));
            s.toe_load = force.from_si(s.toe_load);
            s.largest_force = force.from_si(s.largest_force);
            for at in &mut s.stations {
                at.depth = length.from_si(at.depth);
                at.force = force.from_si(at.force);
                at.settlement = length.from_si(at.settlement);
                at.friction = self.stress.from_si(at.friction);
            }
        }
        for p in &mut pile.settlement_curve {
            p.load = force.from_si(p.load);
            p.settlement = length.from_si(p.settlement);
            p.toe_load = force.from_si(p.toe_load);
            p.toe_settlement = length.from_si(p.toe_settlement);
        }
        for b in pile.lateral.iter_mut().flat_map(|l| &mut l.state) {
            for value in [&mut b.displacement, &mut b.moment_depth, &mut b.shear_depth] {
                *value = length.from_si(*value);
            }
            b.head_moment = moment.from_si(b.head_moment);
            b.moment = moment.from_si(b.moment);
            b.shear = force.from_si(b.shear);
            for at in &mut b.stations {
                at.depth = length.from_si(at.depth);
                at.displacement = length.from_si(at.displacement);
                at.moment = moment.from_si(at.moment);
                at.shear = force.from_si(at.shear);
                at.ground = self.per_length.from_si(at.ground);
            }
        }
        if let Some(b) = &mut pile.broms {
            b.demand = force.from_si(b.demand);
            b.resisted = force.from_si(b.resisted);
            b.moment = moment.from_si(b.moment);
            b.moment_depth = length.from_si(b.moment_depth);
            b.head_moment = moment.from_si(b.head_moment);
        }
        if let Some(b) = &mut pile.buckling {
            b.critical_load = force.from_si(b.critical_load);
            b.effective_length = length.from_si(b.effective_length);
        }
    }

    fn pile_group(&self, group: &mut PileGroup) {
        let (force, length, moment) = (self.force, self.length, self.moment);
        for load in &mut group.loads {
            load.force = load.force.map(|v| force.from_si(v));
            load.moment = load.moment.map(|v| moment.from_si(v));
            let Some(state) = &mut load.state else {
                continue;
            };
            state.displacement = state.displacement.map(|v| length.from_si(v));
            for p in &mut state.piles {
                p.axial = force.from_si(p.axial);
                p.settlement = length.from_si(p.settlement);
                p.displacement = p.displacement.map(|v| length.from_si(v));
                p.shear = p.shear.map(|v| force.from_si(v));
                p.moment = p.moment.map(|v| moment.from_si(v));
                p.torsion = moment.from_si(p.torsion);
            }
        }
        for p in &mut group.piles {
            self.pile_use(&mut p.compression);
            self.pile_use(&mut p.tension);
            self.pile_use(&mut p.shear);
            if let Some(m) = &mut p.moment {
                m.demand = moment.from_si(m.demand);
                m.distance = m.distance.map(|v| length.from_si(v));
            }
        }
        for s in &mut group.sections {
            s.width = s.width.map(|v| length.from_si(v));
            for f in [&mut s.bottom, &mut s.top, &mut s.shear]
                .into_iter()
                .flatten()
            {
                f.moment = moment.from_si(f.moment);
                f.shear = force.from_si(f.shear);
                f.axial = force.from_si(f.axial);
            }
        }
        for p in &mut group.punching {
            for point in &mut p.outline {
                *point = point.map(|v| length.from_si(v));
            }
            for f in [&mut p.force, &mut p.moment].into_iter().flatten() {
                f.force = force.from_si(f.force);
                f.moment = f.moment.map(|v| moment.from_si(v));
            }
        }
        for s in &mut group.struts {
            s.force = force.from_si(s.force);
            s.top = s.top.map(|v| length.from_si(v));
        }
        for t in &mut group.ties {
            t.force = force.from_si(t.force);
        }
        if let Some(concrete) = &mut group.concrete {
            self.group_concrete(concrete);
        }
        if let Some(b) = &mut group.block {
            b.piles = b.piles.map(|v| force.from_si(v));
            b.block = b.block.map(|v| force.from_si(v));
            self.pile_use(&mut b.in_compression);
            if let Some(s) = &mut b.settlement {
                s.load = force.from_si(s.load);
                s.settlement = length.from_si(s.settlement);
            }
        }
    }

    fn slab(&self, at: &mut SlabService) {
        // A moment per length is a force.
        at.moment = self.force.from_si(at.moment);
        at.tension = self.per_length.from_si(at.tension);
    }

    fn action(&self, moment: bool) -> UnitExpression {
        if moment {
            self.moment
        } else {
            self.force
        }
    }

    fn nodes(&self, nodes: &mut [NodeResults]) {
        let radian = UnitSystem::Si.unit(Dimension::ANGLE);
        for node in nodes {
            six(&mut node.displacements, self.length, radian);
            six(&mut node.reactions, self.force, self.moment);
        }
    }

    /// A shape has no fixed size: translations times `factor`, and the rest in proportion.
    fn shape(&self, nodes: &mut [NodeResults], factor: f64) {
        self.nodes(nodes);
        let factor = self.length.to_si(factor);
        for value in nodes
            .iter_mut()
            .flat_map(|n| n.displacements.iter_mut().chain(&mut n.reactions))
        {
            *value *= factor;
        }
    }

    fn end_forces(&self, id: u32, values: &mut [f64], identities: &[Identity]) {
        let identity = find(identities, id, |i| i.id);
        for (entry, value) in values.iter_mut().enumerate() {
            let moment = identity.is_some_and(|i| i.is_moment(entry));
            *value = self.action(moment).from_si(*value);
        }
    }

    fn members(&self, members: &mut [MemberResults], identities: &[Identity]) {
        for member in members {
            self.end_forces(member.id, &mut member.end_forces, identities);
            self.stations(&mut member.stations);
            for section in &mut member.sections {
                // 1/m to 1/length: the inverse of a length.
                section.curvature = self.length.to_si(section.curvature);
                section.axial_force = self.force.from_si(section.axial_force);
                section.moment = self.moment.from_si(section.moment);
                section.curvature_y = section.curvature_y.map(|v| self.length.to_si(v));
                section.moment_y = section.moment_y.map(|v| self.moment.from_si(v));
            }
            for hinge in &mut member.hinges {
                hinge.axial_force = self.force.from_si(hinge.axial_force);
                hinge.moment = hinge.moment.map(|v| self.moment.from_si(v));
            }
            if let Some(isolator) = &mut member.isolator {
                isolator.displacement = isolator.displacement.map(|v| self.length.from_si(v));
                isolator.force = isolator.force.map(|v| self.force.from_si(v));
                isolator.axial_force = self.force.from_si(isolator.axial_force);
                isolator.elongation = self.length.from_si(isolator.elongation);
            }
            for extremes in &mut member.extremes {
                let moment = matches!(extremes.field, Force::T | Force::My | Force::Mz);
                for extreme in [&mut extremes.min, &mut extremes.max] {
                    extreme.value = self.action(moment).from_si(extreme.value);
                }
            }
        }
    }

    fn stations(&self, stations: &mut [Station]) {
        for station in stations {
            six(&mut station.forces, self.force, self.moment);
            self.concurrent(station.concurrent.iter_mut().flatten());
        }
    }

    /// Rows of an axial force and two moments.
    fn concurrent<'a>(&self, rows: impl Iterator<Item = &'a mut [f64; 3]>) {
        for [axial, first, second] in rows {
            *axial = self.force.from_si(*axial);
            *first = self.moment.from_si(*first);
            *second = self.moment.from_si(*second);
        }
    }

    fn crossed(&self, tendons: &mut [SectionTendon]) {
        for tendon in tendons {
            tendon.at = tendon.at.map(|v| self.length.from_si(v));
            tendon.stress = self.stress.from_si(tendon.stress);
        }
    }

    fn pushed(&self, infills: &mut [InfillPart]) {
        for part in infills {
            part.shear = part.shear.map(|v| self.force.from_si(v));
            part.moment = part.moment.map(|v| self.moment.from_si(v));
        }
    }

    fn bending(&self, found: &mut Option<ConcreteBending>) {
        if let Some(bending) = found {
            self.concurrent([&mut bending.force].into_iter());
            self.crossed(&mut bending.tendons);
            self.pushed(&mut bending.infills);
            if let Some(resisted) = &mut bending.resisted {
                self.concurrent([&mut resisted.force].into_iter());
                if let Some(wall) = &mut resisted.wall {
                    self.wall(wall);
                }
            }
        }
    }

    fn wall(&self, wall: &mut BuckledWall) {
        wall.stress = self.stress.from_si(wall.stress);
        wall.critical = self.stress.from_si(wall.critical);
    }

    fn walled(&self, found: &mut Option<ServiceWall>) {
        if let Some(state) = found {
            self.concurrent([&mut state.force].into_iter());
            self.crossed(&mut state.tendons);
            self.pushed(&mut state.infills);
            self.wall(&mut state.wall);
        }
    }

    fn sheared(&self, found: [&mut Option<ConcreteShear>; 3], left: &mut Option<Unresisted>) {
        for shear in found.into_iter().flatten() {
            for value in shear.shear.iter_mut().chain([&mut shear.longitudinal]) {
                *value = self.force.from_si(*value);
            }
            shear.torsion = self.moment.from_si(shear.torsion);
            self.pushed(&mut shear.infills);
            for value in shear.resisted.iter_mut().flatten() {
                *value = self.force.from_si(*value);
            }
        }
        if let Some(left) = left {
            left.shear = left.shear.map(|v| self.force.from_si(v));
            left.torsion = self.moment.from_si(left.torsion);
        }
    }

    fn stressed(&self, found: &mut Option<ServiceStress>) {
        if let Some(state) = found {
            self.concurrent([&mut state.force].into_iter());
            self.crossed(&mut state.tendons);
            self.pushed(&mut state.infills);
            state.stress = self.stress.from_si(state.stress);
        }
    }

    fn cracked(&self, found: &mut Option<ServiceCrack>) {
        if let Some(crack) = found {
            self.concurrent([&mut crack.force].into_iter());
            self.crossed(&mut crack.tendons);
            self.pushed(&mut crack.infills);
            crack.width = self.length.from_si(crack.width);
        }
    }

    fn chosen(&self, found: &mut Option<ChosenOptions>) {
        if let Some(chosen) = found {
            chosen.bar_area = self.area.from_si(chosen.bar_area);
            for bars in &mut chosen.bars {
                bars.area = self.area.from_si(bars.area);
            }
            for stirrups in &mut chosen.stirrups {
                stirrups.area = self.area.from_si(stirrups.area);
                stirrups.spacing = self.length.from_si(stirrups.spacing);
            }
        }
    }

    fn along(&self, stations: &mut [ConcreteStation]) {
        for place in stations {
            self.concurrent(place.force.iter_mut());
            self.pushed(&mut place.infills);
            if let Some(resisted) = place
                .constant_axial
                .as_mut()
                .and_then(|c| c.resisted.as_mut())
            {
                self.concurrent([&mut resisted.force].into_iter());
                if let Some(wall) = &mut resisted.wall {
                    self.wall(wall);
                }
            }
            for moment in place.moments.iter_mut().flatten().flatten() {
                *moment = self.moment.from_si(*moment);
            }
            if let Some(shear) = &mut place.shear {
                let forces = shear.shear.iter_mut().chain([&mut shear.longitudinal]);
                for force in forces.chain(shear.resisted.iter_mut().flatten()) {
                    *force = self.force.from_si(*force);
                }
                shear.torsion = self.moment.from_si(shear.torsion);
            }
            if let Some(bars) = &mut place.bar_stress {
                bars.stress = bars.stress.map(|s| self.stress.from_si(s));
            }
            for steel in &mut place.required_steel {
                for area in steel.area.iter_mut().chain([&mut steel.provided]) {
                    *area = self.area.from_si(*area);
                }
            }
        }
    }

    fn concrete_member(&self, m: &mut ConcreteMember) {
        self.bending(&mut m.strength);
        self.sheared(
            [&mut m.stirrups, &mut m.struts, &mut m.plain],
            &mut m.unresisted,
        );
        self.stressed(&mut m.concrete_stress);
        self.stressed(&mut m.steel_stress);
        self.walled(&mut m.wall_stress);
        self.stressed(&mut m.tendon_stress);
        self.cracked(&mut m.crack_width);
        self.chosen(&mut m.chosen);
        self.along(&mut m.stations);
    }

    fn concrete_strip(&self, s: &mut ConcreteStrip) {
        self.bending(&mut s.strength);
        self.sheared(
            [&mut s.stirrups, &mut s.struts, &mut s.plain],
            &mut s.unresisted,
        );
        self.stressed(&mut s.concrete_stress);
        self.stressed(&mut s.steel_stress);
        self.walled(&mut s.wall_stress);
        self.stressed(&mut s.tendon_stress);
        self.cracked(&mut s.crack_width);
        self.chosen(&mut s.chosen);
        self.along(&mut s.stations);
    }

    fn concrete_strap(&self, s: &mut ConcreteStrap) {
        self.bending(&mut s.strength);
        self.sheared(
            [&mut s.stirrups, &mut s.struts, &mut s.plain],
            &mut s.unresisted,
        );
        self.stressed(&mut s.concrete_stress);
        self.stressed(&mut s.steel_stress);
        self.walled(&mut s.wall_stress);
        self.cracked(&mut s.crack_width);
        self.chosen(&mut s.chosen);
        for s in &mut s.cases {
            self.bending(&mut s.strength);
            self.sheared(
                [&mut s.stirrups, &mut s.struts, &mut s.plain],
                &mut s.unresisted,
            );
            self.stressed(&mut s.concrete_stress);
            self.stressed(&mut s.steel_stress);
            self.walled(&mut s.wall_stress);
            self.cracked(&mut s.crack_width);
        }
        for s in s.force_diagrams.iter_mut().flat_map(|d| &mut d.stations) {
            s.at = self.length.from_si(s.at);
            s.moment = s.moment.map(|v| self.moment.from_si(v));
            s.shear = s.shear.map(|v| self.force.from_si(v));
        }
    }

    fn concrete_wall(&self, w: &mut ConcreteWall) {
        self.bending(&mut w.strength);
        self.sheared(
            [&mut w.stirrups, &mut w.struts, &mut w.plain],
            &mut w.unresisted,
        );
        self.stressed(&mut w.concrete_stress);
        self.stressed(&mut w.steel_stress);
        self.walled(&mut w.wall_stress);
        self.stressed(&mut w.gross_compression);
        self.cracked(&mut w.crack_width);
        self.chosen(&mut w.chosen);
        for sway in &mut w.sway {
            sway.axial = self.force.from_si(sway.axial);
            sway.depth = self.length.from_si(sway.depth);
            sway.length = self.length.from_si(sway.length);
            sway.moment = self.moment.from_si(sway.moment);
        }
    }

    fn shells(&self, shells: &mut [ShellResults]) {
        for point in shells.iter_mut().flat_map(|s| &mut s.points) {
            for (i, value) in point.resultants.iter_mut().enumerate() {
                // A moment per length is a force.
                let moment = (3..6).contains(&i);
                *value = if moment { self.force } else { self.per_length }.from_si(*value);
            }
        }
    }

    fn ground(&self, beds: &mut [GroundResults]) {
        for bed in beds {
            let ends = [&mut bed.max, &mut bed.min];
            for point in ends.into_iter().chain(&mut bed.pressures) {
                point.pressure = self.stress.from_si(point.pressure);
            }
            for force in &mut bed.force {
                *force = self.force.from_si(*force);
            }
        }
    }

    fn member_ground(&self, beds: &mut [MemberGround]) {
        for bed in beds {
            for (values, unit) in [
                (&mut bed.force, self.force),
                (&mut bed.moment, self.moment),
                (&mut bed.about, self.length),
            ] {
                values.iter_mut().for_each(|v| *v = unit.from_si(*v));
            }
            for end in [&mut bed.max, &mut bed.min].into_iter().flatten() {
                end.pressure = self.stress.from_si(end.pressure);
            }
            for station in bed.members.iter_mut().flat_map(|m| &mut m.stations) {
                station.load = station.load.map(|v| self.per_length.from_si(v));
                station.pressure = station.pressure.map(|v| self.stress.from_si(v));
            }
        }
    }

    fn stories(&self, stories: &mut [StoryResults]) {
        for story in stories {
            let groups = story
                .groups
                .iter_mut()
                .flat_map(|g| [&mut g.bottom, &mut g.top]);
            for forces in [&mut story.bottom, &mut story.top]
                .into_iter()
                .chain(groups)
            {
                six(forces, self.force, self.moment);
            }
            let groups = story.groups.iter_mut().map(|g| &mut g.concurrent);
            for cut in groups.chain([&mut story.concurrent]).flatten() {
                self.concurrent(cut.bottom.iter_mut().chain(&mut cut.top));
            }
            if let Some(StoryStiffness {
                stiffness: Some(value),
                ..
            }) = &mut story.lateral
            {
                *value = self.per_length.from_si(*value);
            }
        }
    }

    fn seismic(&self, load: &mut SeismicForces) {
        let forces = load.stories.iter_mut();
        for value in forces
            .flat_map(|s| [&mut s.weight, &mut s.force])
            .chain([&mut load.weight, &mut load.base_shear])
        {
            *value = self.force.from_si(*value);
        }
        for story in &mut load.stories {
            story.torsion = self.moment.from_si(story.torsion);
            for value in story.center.iter_mut().flatten() {
                *value = self.length.from_si(*value);
            }
        }
    }

    fn story(&self, story: &mut Story) {
        let groups = story.groups.iter_mut();
        let points = groups.flat_map(|g| [&mut g.bottom_point, &mut g.top_point]);
        let points = [&mut story.bottom_point, &mut story.top_point]
            .into_iter()
            .chain(points);
        let centers = [&mut story.center_of_mass, &mut story.center_of_rigidity];
        for value in points
            .flatten()
            .flatten()
            .chain(centers.into_iter().flatten().flatten())
            .chain([&mut story.bottom, &mut story.top])
        {
            *value = self.length.from_si(*value);
        }
        for mass in &mut story.mass {
            *mass = self.mass.from_si(*mass);
        }
    }
}

impl Results {
    pub(crate) fn read(document: String, units: UnitSystem) -> Result<Self, ApiError> {
        let mut results: Self =
            serde_json::from_str(&document).map_err(|e| ApiError::InvalidInput(e.to_string()))?;
        results.document = document;
        if units != UnitSystem::Si {
            results.convert(units);
        }
        Ok(results)
    }

    fn convert(&mut self, units: UnitSystem) {
        self.units = units;
        let scale = Scale::new(units);
        let combined = self.combinations.iter_mut().map(|c| &mut c.results);
        let seismic = self.seismic_combinations.iter_mut();
        let seismic = seismic.flat_map(|c| {
            for value in c
                .base_force
                .maximum
                .iter_mut()
                .chain(&mut c.base_force.minimum)
            {
                *value = scale.force.from_si(*value);
            }
            [&mut c.maximum, &mut c.minimum]
        });
        let staged = self.staged.iter_mut().flat_map(|s| &mut s.stages);
        let changes = staged.filter_map(|s| s.change.as_mut());
        for case in self
            .cases
            .iter_mut()
            .chain(combined)
            .chain(seismic)
            .chain(changes)
        {
            scale.nodes(&mut case.nodes);
            scale.members(&mut case.members, &self.identities);
            scale.shells(&mut case.shells);
            scale.ground(&mut case.ground);
            scale.member_ground(&mut case.member_ground);
            case.raft.iter_mut().for_each(|raft| scale.raft(raft));
            scale.stories(&mut case.stories);
            for strut in &mut case.struts {
                strut.force = scale.force.from_si(strut.force);
            }
            case.strips
                .iter_mut()
                .for_each(|s| scale.stations(&mut s.stations));
        }
        for check in &mut self.connection_design {
            check.scale(&scale);
        }
        self.masonry_design.scale(&scale);
        for envelope in &mut self.load_envelopes {
            envelope.scale(&scale);
        }
        for member in &mut self.concrete_members {
            scale.concrete_member(member);
        }
        for strip in &mut self.concrete_strips {
            scale.concrete_strip(strip);
        }
        for wall in &mut self.concrete_walls {
            scale.concrete_wall(wall);
        }
        for truss in &mut self.concrete_trusses {
            if let Some([axial, shear, moment]) = &mut truss.force {
                *moment = scale.moment.from_si(*moment);
                *axial = scale.force.from_si(*axial);
                *shear = scale.force.from_si(*shear);
            }
            for bar in &mut truss.bars {
                bar.force = scale.force.from_si(bar.force);
            }
            for value in truss
                .nodes
                .iter_mut()
                .flat_map(|n| n.at.iter_mut().chain(&mut n.size).flatten())
            {
                *value = scale.length.from_si(*value);
            }
            if let Some(chosen) = &mut truss.chosen {
                for tie in &mut chosen.ties {
                    tie.area = scale.area.from_si(tie.area);
                }
                chosen.volume = scale.length.from_si(scale.area.from_si(chosen.volume));
            }
            if let Some(outside) = &mut truss.outside {
                outside.shear = scale.force.from_si(outside.shear);
                outside.moment = scale.moment.from_si(outside.moment);
                outside.torsion = scale.moment.from_si(outside.torsion);
            }
        }
        for footing in &mut self.footings {
            scale.footing(footing);
        }
        for footing in &mut self.concrete_footings {
            scale.concrete_footing(footing);
        }
        for strap in &mut self.concrete_straps {
            scale.concrete_strap(strap);
        }
        if let Some(masonry) = &mut self.masonry {
            masonry.scale(&scale);
        }
        for wall in &mut self.retaining_walls {
            scale.retaining_wall(wall);
        }
        for wall in &mut self.propped_walls {
            scale.propped_wall(wall);
        }
        scale.connections(&mut self.connections);
        for net in &mut self.cable_networks {
            scale.cable_network(net);
        }
        for line in &mut self.power_lines {
            scale.power_line(line);
        }
        for item in &mut self.tank_walls {
            scale.tank_wall(item);
        }
        for item in &mut self.tank_cells {
            scale.tank_cells(item);
        }
        for item in &mut self.tank_flotation {
            scale.tank_flotation(item);
        }
        for item in &mut self.tank_liquids {
            scale.tank_liquid(item);
        }
        for item in &mut self.elevated_tanks {
            scale.elevated_tank(item);
        }
        for beam in &mut self.composite_beams {
            scale.composite_beam(beam);
        }
        for item in &mut self.silos {
            scale.silo(item);
        }
        for item in &mut self.gravity_dams {
            scale.gravity_dam(item);
        }
        for profile in &mut self.steel_profiles {
            scale.steel_profile(profile);
        }
        for member in &mut self.steel_members {
            scale.steel_member(member);
        }
        for slope in &mut self.slopes {
            scale.slope(slope);
        }
        for slope in &mut self.infinite_slopes {
            scale.slope_displacements(&mut slope.displacements);
        }
        for profile in &mut self.liquefaction {
            scale.liquefaction(profile);
        }
        for wall in &mut self.sheet_walls {
            scale.sheet_wall(wall);
        }
        for anchor in &mut self.anchor_lengths {
            anchor.free_length = scale.length.from_si(anchor.free_length);
        }
        for column in &mut self.site_response {
            scale.site_column(column);
        }
        for p in self.record_spectra.iter_mut().flat_map(|s| &mut s.points) {
            for value in [
                &mut p.displacement,
                &mut p.velocity,
                &mut p.acceleration,
                &mut p.pseudo_acceleration,
            ] {
                *value = scale.length.from_si(*value);
            }
        }
        for footing in &mut self.soil_structure {
            let own = footing.structures.iter_mut().map(|s| &mut s.ground);
            for impedance in footing.impedances.iter_mut().chain(own) {
                for spring in &mut impedance.springs {
                    let turns = matches!(spring.dof, Dof::Rx | Dof::Ry | Dof::Rz);
                    let unit = if turns {
                        scale.moment
                    } else {
                        scale.per_length
                    };
                    spring.stiffness = unit.from_si(spring.stiffness);
                    spring.dashpot = unit.from_si(spring.dashpot);
                }
            }
        }
        for grid in &mut self.stone_columns {
            scale.stone_columns(grid);
        }
        for grid in &mut self.rigid_inclusions {
            scale.rigid_inclusions(grid);
        }
        for v in self.soil_tests.iter_mut().flat_map(|t| &mut t.values) {
            v.value = match v.dimension.as_str() {
                "stress" => scale.stress.from_si(v.value),
                // Force per volume.
                "unit_weight" => scale.length.to_si(scale.stress.from_si(v.value)),
                "velocity" => scale.length.from_si(v.value),
                _ => v.value,
            };
        }
        for pile in &mut self.piles {
            scale.pile(pile);
        }
        for group in &mut self.pile_groups {
            scale.pile_group(group);
        }
        if let Some(staged) = &mut self.staged {
            scale.staged(staged);
        }
        if let Some(solids) = &mut self.solids {
            solids.scale(&scale);
        }
        for slab in &mut self.concrete_slabs {
            // The control of a pushover may be a rotation.
            let curve = self.pushover.as_ref();
            let turns = curve.is_some_and(|c| c.control.dof.starts_with('R'));
            // A moment per length is a force.
            for m in &mut slab.required {
                m.moment = scale.force.from_si(m.moment);
                m.resisted = m.resisted.map(|v| scale.force.from_si(v));
                m.tension = scale.per_length.from_si(m.tension);
            }
            if let Some(used) = &mut slab.strength {
                used.moments = used.moments.map(|v| scale.force.from_si(v));
                used.tension = used.tension.map(|v| scale.per_length.from_si(v));
            }
            if let Some(shear) = &mut slab.shear {
                shear.force = scale.per_length.from_si(shear.force);
            }
            for p in &mut slab.punching {
                for value in [&mut p.distance, &mut p.length]
                    .into_iter()
                    .chain(&mut p.point)
                {
                    *value = scale.length.from_si(*value);
                }
                p.shear = scale.force.from_si(p.shear);
                p.moments = p.moments.map(|m| scale.moment.from_si(m));
                p.stress = scale.stress.from_si(p.stress);
                p.resisted = scale.stress.from_si(p.resisted);
                let path = p.path.iter_mut();
                for at in
                    path.flat_map(|p| std::iter::once(&mut p.worst).chain(&mut p.first_exceeded))
                {
                    at.shear = scale.force.from_si(at.shear);
                    at.moments = at.moments.map(|m| scale.moment.from_si(m));
                    at.stress = scale.stress.from_si(at.stress);
                    at.point = at.point.map(|v| scale.length.from_si(v));
                    if at.displacement.is_some() && !turns {
                        for value in at.displacement.iter_mut().chain(&mut at.previous) {
                            *value = scale.length.from_si(*value);
                        }
                    }
                }
            }
            let stresses = [&mut slab.concrete_stress, &mut slab.steel_stress];
            for found in stresses.into_iter().flatten() {
                found.stress = scale.stress.from_si(found.stress);
                scale.slab(&mut found.at);
            }
            if let Some(crack) = &mut slab.crack_width {
                crack.width = scale.length.from_si(crack.width);
                scale.slab(&mut crack.at);
            }
            if let Some(tension) = &mut slab.tension {
                tension.force = scale.per_length.from_si(tension.force);
            }
            scale.chosen(&mut slab.chosen.along);
            scale.chosen(&mut slab.chosen.across);
            for found in &mut slab.deflections {
                let lines = found.chords.iter_mut();
                let lines = lines.flat_map(|c| [&mut c.length, &mut c.position, &mut c.deflection]);
                let nodes = found.nodes.iter_mut().map(|n| &mut n.deflection);
                for value in nodes.chain(lines).chain([&mut found.deflection]) {
                    *value = scale.length.from_si(*value);
                }
            }
        }
        for beam in &mut self.concrete_deflections {
            for value in beam
                .deflection
                .iter_mut()
                .chain([&mut beam.length, &mut beam.position])
            {
                *value = scale.length.from_si(*value);
            }
        }
        for row in &mut self.concrete_capacity_shears {
            scale.pushed(&mut row.infills);
            row.length = scale.length.from_si(row.length);
            for moment in &mut row.hinges {
                *moment = scale.moment.from_si(*moment);
            }
            if let Some(torsion) = &mut row.torsion {
                *torsion = scale.moment.from_si(*torsion);
            }
            for force in [&mut row.loads, &mut row.shear] {
                *force = scale.force.from_si(*force);
            }
            for hinge in &mut row.hinge_moments {
                hinge.axial = scale.force.from_si(hinge.axial);
                hinge.moments = hinge.moments.map(|m| scale.moment.from_si(m));
            }
        }
        for joint in &mut self.concrete_joints {
            if let Some(found) = &mut joint.strength {
                for moment in [&mut found.columns, &mut found.beams] {
                    *moment = scale.moment.from_si(*moment);
                }
            }
            if let Some(found) = &mut joint.shear {
                for force in [&mut found.chords, &mut found.columns, &mut found.shear] {
                    *force = scale.force.from_si(*force);
                }
            }
        }
        for story in &mut self.stories {
            scale.story(story);
        }
        for load in &mut self.seismic_loads {
            scale.seismic(load);
        }
        // The modal mass keeps being one: the shape grows with the root of the mass unit.
        let normalized = math::sqrt(scale.mass.to_si(1.0));
        for mode in &mut self.modes {
            scale.shape(&mut mode.shape, normalized);
            for participation in &mut mode.participation {
                participation.effective_mass = scale.mass.from_si(participation.effective_mass);
            }
        }
        for mode in self.buckling.iter_mut().flat_map(|b| &mut b.modes) {
            scale.shape(&mut mode.shape, 1.0);
            // As a shape: translations stay and rotations follow the unit of length.
            let length = scale.length.to_si(1.0);
            for member in &mut mode.members {
                for point in &mut member.points {
                    for rotation in &mut point.displacements[3..] {
                        *rotation *= length;
                    }
                    point.twist_rate = point.twist_rate.map(|v| v * length * length);
                }
                let ends = member.end_twist_rates.iter_mut().flatten();
                ends.for_each(|v| *v *= length * length);
            }
        }
        if let Some(history) = &mut self.time_history {
            for value in history.base_shear.iter_mut().flatten() {
                *value = scale.force.from_si(*value);
            }
            for damper in &mut history.dampers {
                let unit = if damper.rotation {
                    scale.moment
                } else {
                    scale.force
                };
                for value in &mut damper.forces {
                    *value = unit.from_si(*value);
                }
            }
            let energy = history.energy.iter_mut().flatten();
            let groups = history.energy_groups.iter_mut();
            let groups = groups.flat_map(|g| g.work.iter_mut().chain(&mut g.damped));
            for value in energy.chain(groups).chain(&mut history.hinge_energy) {
                *value = scale.moment.from_si(*value);
            }
            if let Some(states) = &mut history.histories {
                scale.states(states);
            }
            for node in &mut history.nodes {
                scale.node_history(node);
            }
            for member in &mut history.members {
                for row in &mut member.end_forces {
                    scale.end_forces(member.id, row, &self.identities);
                }
            }
        }
        if let Some(found) = &mut self.harmonic {
            scale.harmonic(found, &self.identities);
        }
        if let Some(found) = &mut self.random_vibration {
            scale.random_vibration(found);
        }
        if let Some(found) = &mut self.moving_loads {
            scale.moving_loads(found);
        }
        if let Some(found) = &mut self.footfall {
            scale.footfall(found);
        }
        if let Some(curve) = &mut self.pushover {
            scale.pushover(curve);
        }
        for envelope in &mut self.envelopes {
            scale.nodes(&mut envelope.nodes);
            scale.members(&mut envelope.members, &self.identities);
            scale.shells(&mut envelope.shells);
            scale.ground(&mut envelope.ground);
            scale.member_ground(&mut envelope.member_ground);
            scale.stories(&mut envelope.stories);
            let strips = envelope.strips.iter_mut();
            strips.for_each(|s| scale.stations(&mut s.stations));
            for force in &mut envelope.base_force {
                *force = scale.force.from_si(*force);
            }
            envelope.base_shear = scale.force.from_si(envelope.base_shear);
            if let Some(residual) = &mut envelope.residual {
                scale.nodes(&mut residual.nodes);
                residual.base_shear = scale.force.from_si(residual.base_shear);
            }
            for story in &mut envelope.accidental_torsion {
                story.force = scale.force.from_si(story.force);
                story.torsion = scale.moment.from_si(story.torsion);
            }
        }
    }

    /// Units of these results, except [`Self::to_json`], which is always in SI.
    pub fn units(&self) -> UnitSystem {
        self.units
    }

    /// Finds a load case.
    pub fn case(&self, name: &str) -> Option<&CaseResults> {
        self.cases.iter().find(|c| c.case == name)
    }

    /// Finds the equivalent lateral force of a case.
    pub fn seismic_load(&self, case: &str) -> Option<&SeismicForces> {
        self.seismic_loads.iter().find(|l| l.case == case)
    }

    /// Finds a combination of static loads and a response spectrum.
    pub fn seismic_combination(&self, id: &str) -> Option<&SeismicCombination> {
        self.seismic_combinations.iter().find(|c| c.id == id)
    }

    /// Finds a combination.
    pub fn combination(&self, id: &str) -> Option<&CaseResults> {
        self.combinations
            .iter()
            .find(|c| c.id == id)
            .map(|c| &c.results)
    }

    /// Buckling modes, by ascending factor.
    pub fn buckling_modes(&self) -> &[BucklingMode] {
        self.buckling.as_ref().map_or(&[], |b| &b.modes)
    }

    /// Response in time, only after a time history analysis.
    pub fn time_history(&self) -> Option<&TimeHistory> {
        self.time_history.as_ref()
    }

    /// Steady vibration, only after a harmonic analysis.
    pub fn harmonic(&self) -> Option<&Harmonic> {
        self.harmonic.as_ref()
    }

    /// Random vibration, only after its analysis.
    pub fn random_vibration(&self) -> Option<&RandomVibration> {
        self.random_vibration.as_ref()
    }

    /// Influence lines and crossings, only after an analysis of moving loads.
    pub fn moving_loads(&self) -> Option<&MovingLoads> {
        self.moving_loads.as_ref()
    }

    /// Vibration by people, only after its analysis.
    pub fn footfall(&self) -> Option<&Footfall> {
        self.footfall.as_ref()
    }

    /// Resistance curve, only after a pushover analysis.
    pub fn pushover(&self) -> Option<&PushoverCurve> {
        self.pushover.as_ref()
    }

    /// Warnings as `code: cause`.
    pub fn warnings(&self) -> impl Iterator<Item = String> + '_ {
        self.warnings
            .iter()
            .map(|w| format!("{}: {}", w.code, w.cause))
    }

    /// The original `results/1` document, in SI.
    pub fn to_json(&self) -> &str {
        &self.document
    }
}
