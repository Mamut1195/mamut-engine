//! Results of `connections`: a list for each type of piece, in the order given.
//!
//! Forces, moments, and signs are those of the input. In each piece, `governing` is the action
//! and the limit that use most of its strength.
use super::{six, Scale};
use serde::Deserialize;

/// Results of `connections`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Connections {
    /// Groups of bolts and welds.
    pub groups: Vec<Group>,
    /// Base plates.
    pub base_plates: Vec<BasePlate>,
    /// T-stubs.
    pub tees: Vec<Tee>,
    /// Bolts between a line that holds the plate and a free edge; `strength` is a force.
    pub held_bolts: Vec<YieldPlate>,
    /// End plates; `strength` is a moment.
    pub end_plates: Vec<YieldPlate>,
    /// Faces of tubes.
    pub tube_faces: Vec<TubeFace>,
    /// Mechanisms of the input; `strength` is a force.
    pub yield_lines: Vec<YieldPlate>,
    /// Blocks that tear out with their bolts.
    pub block_shears: Vec<BlockShear>,
    /// Whitmore sections.
    pub whitmore_sections: Vec<WhitmoreSection>,
    /// Gusset plates of braces.
    pub gussets: Vec<Gusset>,
    /// Splices.
    pub splices: Vec<Splice>,
    /// Shear connections with a plate.
    pub shear_plates: Vec<ShearPlate>,
    /// Shear connections with two angles.
    pub double_angles: Vec<DoubleAngle>,
    /// Panel zones.
    pub panels: Vec<Panel>,
    /// Joints by components.
    pub joints: Vec<Joint>,
    /// Webs under a force across their flange.
    pub web_forces: Vec<WebForce>,
    /// Flanges of columns that bolts pull; `strength` is a moment.
    pub column_flanges: Vec<YieldPlate>,
    /// Sections of members and plates.
    pub sections: Vec<MemberSection>,
    /// Bars and plates in tension or compression.
    pub ties: Vec<Tie>,
    /// Tubes with two branches.
    pub tube_joints: Vec<TubeJoint>,
    /// Beams that yield away from their columns.
    pub beam_hinges: Vec<BeamHinge>,
    /// Columns against the beams of their joint.
    pub column_beams: Vec<ColumnBeam>,
    /// Round tubes with their branches.
    pub round_joints: Vec<RoundJoint>,
    /// Sizes of bolts and welds.
    pub layouts: Vec<Layout>,
    /// Sums of the forces at a node.
    pub balances: Vec<Balance>,
    /// The worst of all the pieces that give a strength.
    pub governing: Option<Limit>,
    /// Pieces with some action that nothing balances: `governing` does not count it.
    pub unstable: Vec<String>,
    /// Layouts and balances that pass a limit: `governing` does not count them.
    pub unmet: Vec<String>,
}

/// Piece of a connection compared with the forces at a node.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ConnectionCheck {
    /// Its ID.
    pub id: String,
    /// Piece that it uses.
    pub piece: String,
    /// Node.
    pub node: u32,
    /// Member whose end loads it; none for a reaction or a panel.
    #[serde(default)]
    pub member: Option<u32>,
    /// The state that uses most of a strength; none if the piece gives no strength.
    #[serde(default)]
    pub governing: Option<ConnectionGoverning>,
    /// A state that nothing balances: the piece fails, and `governing` does not count it.
    #[serde(default)]
    pub unstable: Option<ConnectionState>,
    /// Forces that the piece does not take, the largest of each: something else has to.
    #[serde(default)]
    pub left_out: Option<ConnectionForces>,
    /// Stiffness that the joint gives to the end of the member, if its check asks for it.
    #[serde(default)]
    pub semi_rigid: Option<SemiRigidEnd>,
    /// Every limit, with `all_limits`.
    #[serde(default)]
    pub limits: Vec<LimitState>,
}

/// Stiffness of a joint in the analysis of its structure.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SemiRigidEnd {
    /// The one of the analysis, moment per rad.
    pub stiffness: f64,
    /// That of the joint before any row yields, moment per rad.
    pub initial: f64,
    /// Case or combination that sets it.
    pub from: String,
    /// Moment of the end there; positive when it pulls the rows above.
    pub moment: f64,
    /// Turn of the end with respect to its node, rad.
    pub rotation: f64,
    /// At which the first row breaks, rad; none if they yield forever.
    #[serde(default)]
    pub rotation_capacity: Option<f64>,
    /// From `stiffness` to that of the joint at `rotation`, relative. Above the tolerance, the
    /// search did not end.
    pub change: f64,
    /// Analyses that it took.
    pub iterations: usize,
    /// Axial force of that case, tension positive, if it counts in the stiffness.
    #[serde(default)]
    pub axial: Option<f64>,
    /// Shear of the panel over that of this beam alone, with a beam at the other side. Below zero,
    /// the other one turns the panel back.
    #[serde(default)]
    pub shear_ratio: Option<f64>,
}

/// Forces of the member on the piece, in the axes of the piece.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct ConnectionForces {
    /// Along x, y, and z.
    pub force: [f64; 3],
    /// About x, y, and z, at the origin of the piece.
    pub moment: [f64; 3],
}

/// State of a [`ConnectionCheck`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ConnectionState {
    /// Case or combination.
    pub from: String,
    /// Name of its action in the piece of [`Connections`].
    pub action: String,
    /// Forces that act together.
    #[serde(flatten)]
    pub forces: ConnectionForces,
}

/// State that governs a [`ConnectionCheck`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ConnectionGoverning {
    /// Demand over strength: up to 1 it resists.
    pub utilization: f64,
    /// Name of the limit, as in [`Limit::limit`].
    pub limit: String,
    /// Place of the bolt, weld, anchor, side, or section that governs, from 0.
    #[serde(default)]
    pub index: Option<usize>,
    /// Group that governs, when it is not the piece of the check.
    #[serde(default)]
    pub piece: Option<String>,
    /// What loads it.
    #[serde(flatten)]
    pub state: ConnectionState,
}

impl ConnectionCheck {
    pub(super) fn scale(&mut self, to: &Scale) {
        to.limits(&mut self.limits);
        let governing = self.governing.as_mut().map(|g| &mut g.state.forces);
        let unstable = self.unstable.as_mut().map(|s| &mut s.forces);
        let all = [governing, unstable, self.left_out.as_mut()];
        for forces in all.into_iter().flatten() {
            forces.force = forces.force.map(|v| to.force.from_si(v));
            forces.moment = forces.moment.map(|v| to.moment.from_si(v));
        }
        if let Some(end) = &mut self.semi_rigid {
            for value in [&mut end.stiffness, &mut end.initial, &mut end.moment] {
                *value = to.moment.from_si(*value);
            }
            if let Some(axial) = &mut end.axial {
                *axial = to.force.from_si(*axial);
            }
        }
    }
}

/// What governs under an action.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Limit {
    /// Piece that governs, when it is not the one that has this value.
    #[serde(default)]
    pub piece: Option<String>,
    /// Action.
    pub action: String,
    /// Name of the limit, as `bolt`, `tearing`, or `plate`.
    pub limit: String,
    /// Place of the bolt, weld, anchor, side, or section that governs, from 0.
    #[serde(default)]
    pub index: Option<usize>,
    /// Part of the strength in use when the whole action grows: up to 1 it resists.
    pub utilization: f64,
}

/// One limit under an action, with `all_limits`. A limit of several effects at once has unit
/// `1`: its demand is the part of the strength in use, and its strength is 1.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct LimitState {
    /// Its name, as in [`Limit::limit`].
    pub limit: String,
    /// Place of the bolt, weld, anchor, side, section, branch, or row, from 0.
    #[serde(default)]
    pub index: Option<usize>,
    /// Place in `plates` of a group, or of the metal at a weld, from 0.
    #[serde(default)]
    pub plate: Option<usize>,
    /// What reaches the piece.
    pub demand: f64,
    /// What it resists.
    pub strength: f64,
    /// SI unit of both, which says what quantity they are: `1`, `N`, `N/m`, `N·m`,
    /// `N·m/m`, or `Pa`.
    /// The values are in the units of the results.
    pub unit: String,
    /// Demand over strength: up to 1 it resists.
    pub utilization: f64,
    /// Only in a [`ConnectionCheck`]: the case or combination.
    #[serde(default)]
    pub from: Option<String>,
    /// Anchors that tear the concrete together, from 0.
    #[serde(default)]
    pub anchors: Vec<usize>,
    /// How the strength of the concrete that they tear is made.
    #[serde(default)]
    pub body: Option<ConcreteBody>,
    /// Only in a [`ConnectionCheck`]: the group that has it, when it is not the piece.
    #[serde(default)]
    pub piece: Option<String>,
}

/// Movement of a loaded part.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Motion {
    /// Of the origin, along x, y, and z.
    pub translation: [f64; 3],
    /// About x, y, and z, rad.
    pub rotation: [f64; 3],
}

/// Force and moment at a point of the plane of the connection.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PointForce {
    /// Along x, y, and z.
    pub force: [f64; 3],
    /// About x, y, and z through `at`.
    pub moment: [f64; 3],
    /// Point.
    pub at: [f64; 2],
}

/// Where an action comes from, when another piece gives it with `sends`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Origin {
    /// Piece that gives it; none for an action of the input.
    pub piece: Option<String>,
    /// Which one of its forces, as `top` or `with_gravity`.
    pub part: Option<String>,
    /// What this piece does not take of it: something else has to.
    pub left_out: Option<SectionForces>,
}

/// Group of bolts and welds.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Group {
    /// ID.
    pub id: String,
    /// At the origin, for `[ux, uy, uz, rx, ry, rz]`, if the input gives that of the connectors.
    #[serde(default)]
    pub stiffness: Option<[[f64; 6]; 6]>,
    /// Its own actions, and then those that other pieces send.
    pub actions: Vec<GroupState>,
    /// The worst of them.
    #[serde(default)]
    pub governing: Option<Limit>,
}

/// A [`Group`] under an action.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct GroupState {
    /// Action.
    pub action: String,
    /// Piece that sends it.
    #[serde(default)]
    pub piece: Option<String>,
    /// Which force of that piece it is, if it comes from its `sends`.
    #[serde(default)]
    pub part: Option<String>,
    /// Force on each bolt. By the instantaneous center, those when the group reaches its
    /// strength, which are not proportional to the action.
    #[serde(default)]
    pub bolts: Vec<[f64; 3]>,
    /// Force per length at both ends of each weld, only of the elastic method.
    #[serde(default)]
    pub welds: Vec<[[f64; 3]; 2]>,
    /// Movement of the loaded part, at the state of `bolts`.
    #[serde(default)]
    pub motion: Option<Motion>,
    /// Instantaneous center; `None` if the group does not turn.
    #[serde(default)]
    pub center: Option<[f64; 2]>,
    /// What governs.
    #[serde(default)]
    pub governing: Option<Limit>,
    /// Every limit, with `all_limits`.
    #[serde(default)]
    pub limits: Vec<LimitState>,
}

/// Base plate.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct BasePlate {
    /// ID.
    pub id: String,
    /// In the order given.
    pub actions: Vec<BasePlateAction>,
    /// The worst of them.
    #[serde(default)]
    pub governing: Option<Limit>,
    /// Actions that the support and the anchors cannot balance.
    #[serde(default)]
    pub unstable: Vec<String>,
}

/// A [`BasePlate`] under an action.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct BasePlateAction {
    /// Action.
    pub action: String,
    /// `None` when the action passes what the plate resists.
    #[serde(default)]
    pub state: Option<BasePlateState>,
    /// At the right, left, top, and bottom sides of the column.
    #[serde(default)]
    pub bending: Vec<PlateSide>,
    /// Shear that does not reach the anchors, if something takes shear.
    #[serde(default)]
    pub base_shear: Option<BaseShear>,
    /// Of each anchor, with prying and shear, if the input has friction, lugs, `anchorage`, or the shear
    /// or prying of the anchors.
    #[serde(default)]
    pub anchor_forces: Vec<AnchorForce>,
    /// What the bars around the anchors take, if the input has them.
    #[serde(default)]
    pub reinforcement: Option<AnchorBars>,
    /// What governs.
    #[serde(default)]
    pub governing: Option<Limit>,
    /// Every limit, with `all_limits`.
    #[serde(default)]
    pub limits: Vec<LimitState>,
}

/// Shear of a [`BasePlate`] that friction and lugs take.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct BaseShear {
    /// That friction takes.
    pub friction: f64,
    /// That it resists.
    pub friction_strength: f64,
    /// Along x and y, on each lug.
    pub lugs: Vec<[f64; 2]>,
}

/// What the bars around the anchors of a [`BasePlate`] take in place of the concrete.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct AnchorBars {
    /// Force of each bar in tension, if they have places.
    pub bars: Vec<f64>,
    /// From the resultant of the anchors to that of the bars.
    pub offset: Option<f64>,
    /// Force that each direction of shear compares with its strength.
    pub shear: Vec<f64>,
    /// Sum of the shears of the anchors that no bar takes.
    pub shear_left: Option<f64>,
}

/// Forces of an anchor of a [`BasePlate`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct AnchorForce {
    /// With its prying.
    pub tension: f64,
    /// Along x and y.
    pub shear: [f64; 2],
    /// Part of the tension, if the input asks for it.
    #[serde(default)]
    pub prying: Option<f64>,
}

/// Body of concrete that anchors or a lug tear out. Its strength is `single × area / full_area`
/// times the four factors.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ConcreteBody {
    /// Projected area.
    pub area: f64,
    /// That of one anchor far from edges.
    pub full_area: f64,
    /// Strength of that anchor.
    pub single: f64,
    /// Depth, or distance to the edge, that the strength uses.
    pub reach: f64,
    /// Of the forces, along x and y, or along the edge and 0.
    pub eccentricity: [f64; 2],
    /// Of the eccentricity.
    pub eccentricity_factor: f64,
    /// Of an edge or corner.
    pub edge_factor: f64,
    /// Of splitting.
    pub splitting_factor: f64,
    /// Of a thin block.
    pub thickness_factor: f64,
}

/// Equilibrium of a [`BasePlate`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct BasePlateState {
    /// Movement of the plate; along z, positive away from the support.
    pub motion: Motion,
    /// Tension of each anchor.
    pub anchors: Vec<f64>,
    /// Resultant of the pressure.
    pub compression: f64,
    /// Where it acts; `None` without contact.
    #[serde(default)]
    pub compression_at: Option<[f64; 2]>,
    /// Largest pressure.
    pub peak_pressure: f64,
    /// Area in contact.
    pub contact_area: f64,
    /// Tangent stiffness at the origin, for `[uz, rx, ry]`.
    pub stiffness: [[f64; 3]; 3],
}

/// Bending of a [`BasePlate`] at a side of the column.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PlateSide {
    /// `right`, `left`, `top`, or `bottom`.
    pub side: String,
    /// Length of its line inside the plate.
    pub width: f64,
    /// Moment of the pressure beyond the line.
    pub pressure: f64,
    /// Moment of the anchors beyond the line, negative.
    pub anchors: f64,
    /// Shear across the line, positive away from the support.
    pub shear: f64,
    /// The larger of both moments, each over its own width.
    pub moment_per_width: f64,
}

/// T-stub, for one bolt.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Tee {
    /// ID.
    pub id: String,
    /// The least of the three mechanisms.
    pub strength: f64,
    /// `flange`, `flange_and_bolt`, or `bolt`.
    pub failure: String,
    /// Load that yields the flange at the stem and at the bolt.
    pub flange: f64,
    /// Load that yields the stem and breaks the bolt with prying.
    pub flange_and_bolt: f64,
    /// Load that breaks the bolt without prying.
    pub bolt: f64,
    /// Elastic, of this half.
    #[serde(default)]
    pub stiffness: Option<f64>,
    /// In the order given.
    pub actions: Vec<TeeState>,
    /// The worst of them.
    #[serde(default)]
    pub governing: Option<Limit>,
}

/// A [`Tee`] under a force.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct TeeState {
    /// Action.
    pub action: String,
    /// Where it comes from.
    #[serde(flatten)]
    pub origin: Origin,
    /// With the least prying that keeps the stem within its moment; `None` past the strength.
    #[serde(default)]
    pub plastic: Option<Prying>,
    /// Elastic, if the input gives a stiffness.
    #[serde(default)]
    pub elastic: Option<Prying>,
    /// Elastic opening at the stem.
    #[serde(default)]
    pub opening: Option<f64>,
    /// What governs.
    #[serde(default)]
    pub governing: Option<Limit>,
    /// Every limit, with `all_limits`.
    #[serde(default)]
    pub limits: Vec<LimitState>,
}

/// Forces in a [`Tee`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Prying {
    /// Force at the edge.
    pub prying: f64,
    /// Force of the bolt, with prying.
    pub bolt: f64,
    /// Moment of the flange at the stem.
    pub stem: f64,
    /// Moment of the flange at the bolt.
    pub bolt_line: f64,
}

/// An action and what governs under it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ActionUse {
    /// Action.
    pub action: String,
    /// Where it comes from.
    #[serde(flatten)]
    pub origin: Origin,
    /// What governs.
    #[serde(default)]
    pub governing: Option<Limit>,
    /// Every limit, with `all_limits`.
    #[serde(default)]
    pub limits: Vec<LimitState>,
}

/// Plate that fails by yield lines.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct YieldPlate {
    /// ID.
    pub id: String,
    /// Force or moment of its best mechanism.
    pub strength: f64,
    /// Of a held bolt: `fan` or `straight`.
    #[serde(default)]
    pub mechanism: Option<String>,
    /// Of a held bolt: flange of a T-stub with the same strength.
    #[serde(default)]
    pub effective_length: Option<f64>,
    /// In the order given.
    pub actions: Vec<ActionUse>,
    /// The worst of them.
    #[serde(default)]
    pub governing: Option<Limit>,
}

/// Face of a tube.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct TubeFace {
    /// ID.
    pub id: String,
    /// Strength to a force alone.
    pub force: f64,
    /// Strength to a moment along the tube alone.
    #[serde(default)]
    pub moment_along: Option<f64>,
    /// Strength to a moment across the tube alone.
    #[serde(default)]
    pub moment_across: Option<f64>,
    /// Axial strength of the walls of the branch, if the input has them.
    #[serde(default)]
    pub branch: Option<f64>,
    /// In the order given; the parts of the three strengths add up.
    pub actions: Vec<TubeFaceState>,
    /// The worst of them.
    #[serde(default)]
    pub governing: Option<Limit>,
}

/// Weakest block of a plate.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct BlockShear {
    /// ID.
    pub id: String,
    /// Force that tears it out.
    pub strength: f64,
    /// Net area in tension.
    pub tension_area: f64,
    /// Gross area in shear.
    pub shear_gross: f64,
    /// Net area in shear.
    pub shear_net: f64,
    /// Gaps between lines of bolts that tear in tension, from the right side looking along the
    /// load.
    pub torn: Vec<usize>,
    /// In the order given.
    pub actions: Vec<ActionUse>,
    /// The worst of them.
    #[serde(default)]
    pub governing: Option<Limit>,
}

/// Whitmore section.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct WhitmoreSection {
    /// ID.
    pub id: String,
    /// Width inside the plate.
    pub width: f64,
    /// Width without the edges of the plate.
    pub spread: f64,
    /// Ends of the section.
    pub ends: [[f64; 2]; 2],
    /// Force that it resists.
    #[serde(default)]
    pub strength: Option<f64>,
    /// Without the holes of the last row, if the input asks for it.
    #[serde(default)]
    pub net_strength: Option<f64>,
    /// Of the plate in front of it, up to its edges, if the input asks for its buckling.
    #[serde(default)]
    pub free_length: Option<f64>,
    /// Under a push.
    #[serde(default)]
    pub buckling: Option<Buckled>,
    /// In the order given.
    pub actions: Vec<ActionUse>,
    /// The worst of them.
    #[serde(default)]
    pub governing: Option<Limit>,
}

/// Gusset plate of a brace.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Gusset {
    /// ID.
    pub id: String,
    /// Place `along_beam` of the joint with the beam that leaves the column without moment there.
    pub uniform_length: f64,
    /// In the order given.
    pub actions: Vec<GussetState>,
    /// The worst of its groups.
    #[serde(default)]
    pub governing: Option<Limit>,
}

/// Forces between the pieces of a [`Gusset`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct GussetState {
    /// Action.
    pub action: String,
    /// Of the gusset on the beam.
    pub on_beam: PointForce,
    /// Of the gusset on the column.
    pub on_column: PointForce,
    /// Of the beam on the column.
    pub beam_on_column: PointForce,
    /// Largest moment that they leave in the column.
    pub column_moment: f64,
    /// What governs in its groups.
    #[serde(default)]
    pub governing: Option<Limit>,
    /// Every limit, with `all_limits`.
    #[serde(default)]
    pub limits: Vec<LimitState>,
}

/// Splice of a flanged member.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Splice {
    /// ID.
    pub id: String,
    /// In the order given.
    pub actions: Vec<SpliceState>,
    /// The worst of them.
    #[serde(default)]
    pub governing: Option<Limit>,
}

/// Forces in the plates of a [`Splice`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SpliceState {
    /// Action.
    pub action: String,
    /// Where it comes from.
    #[serde(flatten)]
    pub origin: Origin,
    /// In the plates of the top flange; tension positive.
    pub top: f64,
    /// In those of the bottom flange.
    pub bottom: f64,
    /// In the web plates at the joint.
    pub web: SectionForces,
    /// Forces of the top and of the bottom flange in their own planes, with `lateral`.
    #[serde(default)]
    pub flanges: Vec<SectionForces>,
    /// In each plate of the top flange, if the input divides them.
    #[serde(default)]
    pub top_plates: Vec<f64>,
    /// In each one of the bottom flange.
    #[serde(default)]
    pub bottom_plates: Vec<f64>,
    /// What governs.
    #[serde(default)]
    pub governing: Option<Limit>,
    /// Every limit, with `all_limits`.
    #[serde(default)]
    pub limits: Vec<LimitState>,
}

/// Forces of a section about its center.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct SectionForces {
    /// Tension positive.
    pub axial: f64,
    /// Shear.
    pub shear: f64,
    /// Positive when it pulls the top.
    pub moment: f64,
}

/// Shear connection with a plate.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ShearPlate {
    /// ID.
    pub id: String,
    /// In the order given.
    pub actions: Vec<ShearPlateState>,
    /// The worst of them.
    #[serde(default)]
    pub governing: Option<Limit>,
}

/// A [`ShearPlate`] under a force of the beam.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ShearPlateState {
    /// Action.
    pub action: String,
    /// Where it comes from.
    #[serde(flatten)]
    pub origin: Origin,
    /// Sections of the plate, in the order given.
    pub sections: Vec<PlateSection>,
    /// Of a through plate: forces on the near face and on the far one.
    #[serde(default)]
    pub faces: Option<[[f64; 2]; 2]>,
    /// What governs, in its sections or in its groups.
    #[serde(default)]
    pub governing: Option<Limit>,
    /// Every limit, with `all_limits`.
    #[serde(default)]
    pub limits: Vec<LimitState>,
}

/// Forces and elastic stresses in a section of a [`ShearPlate`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PlateSection {
    /// Tension positive.
    pub axial: f64,
    /// Positive down on the side of the beam.
    pub shear: f64,
    /// Positive when it pulls the top.
    pub moment: f64,
    /// Normal stress at the top and the bottom.
    pub edges: [f64; 2],
    /// Mean shear stress.
    pub shear_stress: f64,
}

/// Shear connection with two angles.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct DoubleAngle {
    /// ID.
    pub id: String,
    /// In the order given.
    pub actions: Vec<DoubleAngleState>,
    /// The worst of its groups.
    #[serde(default)]
    pub governing: Option<Limit>,
}

/// A [`DoubleAngle`] under a force of the beam.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct DoubleAngleState {
    /// Action.
    pub action: String,
    /// Where it comes from.
    #[serde(flatten)]
    pub origin: Origin,
    /// On the group in the web, for both angles.
    pub web_leg: PointForce,
    /// On the group of one leg at the support.
    pub support_leg: PointForce,
    /// What governs in its groups.
    #[serde(default)]
    pub governing: Option<Limit>,
    /// Every limit, with `all_limits`.
    #[serde(default)]
    pub limits: Vec<LimitState>,
}

/// Panel zone.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Panel {
    /// ID.
    pub id: String,
    /// Shear with the web and the corners yielded.
    pub strength: f64,
    /// Shear over strain, elastic.
    pub stiffness: f64,
    /// Moment over strain, elastic.
    pub rotational_stiffness: f64,
    /// In the order given.
    pub actions: Vec<PanelState>,
    /// The worst of them.
    #[serde(default)]
    pub governing: Option<Limit>,
}

/// Shear of a [`Panel`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PanelState {
    /// Action.
    pub action: String,
    /// Shear.
    pub shear: f64,
    /// What each doubler plate takes, if the input gives them.
    #[serde(default)]
    pub doublers: Vec<DoublerState>,
    /// What governs.
    #[serde(default)]
    pub governing: Option<Limit>,
    /// Every limit, with `all_limits`.
    #[serde(default)]
    pub limits: Vec<LimitState>,
}

/// Doubler plate of a [`Panel`] under an action.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct DoublerState {
    /// Its part of the shear.
    pub shear: f64,
    /// Force per length along its four edges.
    pub flow: f64,
}

/// Joint by components.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Joint {
    /// ID.
    pub id: String,
    /// Those of each row, when some are given by their geometry.
    #[serde(default)]
    pub components: Vec<Vec<Component>>,
    /// In the order given.
    pub actions: Vec<JointState>,
    /// The worst of them.
    #[serde(default)]
    pub governing: Option<Limit>,
    /// Actions whose axial force alone passes what the rows resist, or whose moment has no rows.
    #[serde(default)]
    pub unstable: Vec<String>,
}

/// A [`Joint`] under a moment and an axial force. An unstable action has only its name.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct JointState {
    /// Action.
    pub action: String,
    /// Where it comes from.
    #[serde(flatten)]
    pub origin: Origin,
    /// Moment that it reaches with that axial force, with the sign of the action.
    #[serde(default)]
    pub strength: Option<f64>,
    /// Shear of the panel over the force of its row, if the action gives it.
    #[serde(default)]
    pub shear_ratio: Option<f64>,
    /// Moment over rotation at the start, without axial force.
    #[serde(default)]
    pub initial_stiffness: Option<f64>,
    /// Moment over rotation, if the input asks for it.
    #[serde(default)]
    pub secant_stiffness: Option<f64>,
    /// At which a row breaks, rad; `None` if all of them yield without end.
    #[serde(default)]
    pub rotation_capacity: Option<f64>,
    /// Under the action, rad; `None` past the strength.
    #[serde(default)]
    pub rotation: Option<f64>,
    /// Separation of the faces at the axis.
    #[serde(default)]
    pub opening: Option<f64>,
    /// Force of each row; tension positive.
    #[serde(default)]
    pub forces: Vec<f64>,
    /// `[rotation, moment]` at each of `rotations`, up to that at which a row breaks.
    #[serde(default)]
    pub curve: Vec<[f64; 2]>,
    /// What governs.
    #[serde(default)]
    pub governing: Option<Limit>,
    /// Every limit, with `all_limits`.
    #[serde(default)]
    pub limits: Vec<LimitState>,
}

/// Web of a member under a force across its flange. Its strengths are forces, without stiffeners.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct WebForce {
    /// ID.
    pub id: String,
    /// That yields the web.
    #[serde(default)]
    pub yielding: Option<f64>,
    /// That cripples it.
    #[serde(default)]
    pub crippling: Option<f64>,
    /// That buckles it, with an equal one at the other flange.
    #[serde(default)]
    pub buckling: Option<f64>,
    /// That bends the flange when it is pulled.
    #[serde(default)]
    pub flange_bending: Option<f64>,
    /// In the order given.
    pub actions: Vec<WebForceState>,
    /// The worst of them.
    #[serde(default)]
    pub governing: Option<Limit>,
}

/// A [`WebForce`] under an action.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct WebForceState {
    /// ID of the action.
    pub action: String,
    /// Where it comes from.
    #[serde(flatten)]
    pub origin: Origin,
    /// Force that counts, with the moment; positive when it pulls.
    pub force: f64,
    /// Part of it that the stiffeners take, if there are any.
    #[serde(default)]
    pub stiffener_force: Option<f64>,
    /// What governs.
    #[serde(default)]
    pub governing: Option<Limit>,
    /// Every limit, with `all_limits`.
    #[serde(default)]
    pub limits: Vec<LimitState>,
}

/// Part that can buckle.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Buckled {
    /// Root of the yield load over the critical one.
    pub slenderness: f64,
    /// Reduction of the curve.
    pub reduction: f64,
    /// Force that it resists.
    pub strength: f64,
}

/// Properties of a section.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct SectionSize {
    /// Area.
    pub area: f64,
    /// Area that takes shear.
    pub shear_area: f64,
    /// Height of the centroid.
    pub centroid: f64,
    /// Inertia about it.
    pub inertia: f64,
    /// Plastic modulus.
    pub plastic_modulus: f64,
}

/// Section of a member or a plate.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MemberSection {
    /// ID.
    pub id: String,
    /// Whole.
    pub gross: SectionSize,
    /// Without its holes.
    #[serde(default)]
    pub net: Option<SectionSize>,
    /// In the order given.
    pub actions: Vec<MemberSectionState>,
    /// The worst of them.
    #[serde(default)]
    pub governing: Option<Limit>,
}

/// Forces at a [`MemberSection`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MemberSectionState {
    /// ID of the action.
    pub action: String,
    /// Where it comes from.
    #[serde(flatten)]
    pub origin: Origin,
    /// Tension positive.
    pub axial: f64,
    /// Shear.
    pub shear: f64,
    /// With that of the shear; positive pulls the top.
    pub moment: f64,
    /// What governs.
    #[serde(default)]
    pub governing: Option<Limit>,
    /// Every limit, with `all_limits`.
    #[serde(default)]
    pub limits: Vec<LimitState>,
}

/// Bar or plate in tension or compression.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Tie {
    /// ID.
    pub id: String,
    /// Whole area.
    pub area: f64,
    /// Area through the worst line of holes.
    pub net_area: f64,
    /// Part of the net area that works.
    pub lag: f64,
    /// Under a push, if the input asks for it.
    #[serde(default)]
    pub buckling: Option<Buckled>,
    /// In the order given.
    pub actions: Vec<ActionUse>,
    /// The worst of them.
    #[serde(default)]
    pub governing: Option<Limit>,
}

/// A [`TubeFace`] under an action.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct TubeFaceState {
    /// ID of the action.
    pub action: String,
    /// Where it comes from.
    #[serde(flatten)]
    pub origin: Origin,
    /// What the stress of the chord leaves of the strength of its face, if the input has it.
    #[serde(default)]
    pub chord_factor: Option<f64>,
    /// What governs.
    #[serde(default)]
    pub governing: Option<Limit>,
    /// Every limit, with `all_limits`.
    #[serde(default)]
    pub limits: Vec<LimitState>,
}

/// Tube with two branches, with a gap between them or that overlap.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct TubeJoint {
    /// ID.
    pub id: String,
    /// Overlap over the foot of the branch on top, if the branches overlap.
    #[serde(default)]
    pub overlap: Option<f64>,
    /// Length of the common foot of both on the chord, if they overlap.
    #[serde(default)]
    pub foot: Option<f64>,
    /// In the order given.
    pub actions: Vec<TubeJointState>,
    /// The worst of them.
    #[serde(default)]
    pub governing: Option<Limit>,
}

/// A [`TubeJoint`] under an action.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct TubeJointState {
    /// ID of the action.
    pub action: String,
    /// Force of each branch across the face.
    pub normal: [f64; 2],
    /// Their sum, which the chord takes in bending.
    pub out_of_balance: f64,
    /// Force of both along the chord.
    pub along: f64,
    /// Moment of both along the chord about the middle of their common foot, if they overlap.
    /// Positive when it pulls the end of the second one.
    #[serde(default)]
    pub face_moment: Option<f64>,
    /// What the stress of the chord leaves of the strength of its face, if the input has it.
    #[serde(default)]
    pub chord_factor: Option<f64>,
    /// What governs.
    #[serde(default)]
    pub governing: Option<Limit>,
    /// Every limit, with `all_limits`.
    #[serde(default)]
    pub limits: Vec<LimitState>,
}

/// Round tube with its branches.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RoundJoint {
    /// ID.
    pub id: String,
    /// In the order given.
    pub actions: Vec<RoundJointState>,
    /// The worst of them.
    #[serde(default)]
    pub governing: Option<Limit>,
}

/// A [`RoundJoint`] under an action.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct RoundJointState {
    /// ID of the action.
    pub action: String,
    /// Force of each branch across the chord.
    pub normal: Vec<f64>,
    /// Force of all of them along the chord.
    pub along: f64,
    /// The least that the stress of the chord leaves of its strength at a branch, if the input
    /// has it.
    #[serde(default)]
    pub chord_factor: Option<f64>,
    /// What governs.
    #[serde(default)]
    pub governing: Option<Limit>,
    /// Every limit, with `all_limits`.
    #[serde(default)]
    pub limits: Vec<LimitState>,
}

/// Layout of bolts and welds.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Layout {
    /// ID.
    pub id: String,
    /// The extreme of each size.
    pub sizes: Vec<LayoutSize>,
    /// Names of those that pass their limit.
    #[serde(default)]
    pub unmet: Vec<String>,
}

/// Size of a [`Layout`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct LayoutSize {
    /// Its name, as `least_spacing` or `most_edge`.
    pub size: String,
    /// In the drawing.
    pub value: f64,
    /// That of the input.
    #[serde(default)]
    pub limit: Option<f64>,
    /// Whether it is within the limit.
    #[serde(default)]
    pub meets: Option<bool>,
    /// Bolts that it goes between, from 0.
    #[serde(default)]
    pub bolts: Vec<usize>,
    /// Welds that it goes between, from 0.
    #[serde(default)]
    pub welds: Vec<usize>,
    /// Edge from which it goes, from 0.
    #[serde(default)]
    pub edge: Option<usize>,
}

/// Sum of the forces at a node.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Balance {
    /// ID.
    pub id: String,
    /// In the order given.
    pub actions: Vec<BalanceState>,
    /// Actions that leave more than the input allows.
    #[serde(default)]
    pub unmet: Vec<String>,
}

/// What the forces of an action leave at a node.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct BalanceState {
    /// ID of the action.
    pub action: String,
    /// Along x, y, and z.
    pub force: [f64; 3],
    /// About x, y, and z through the node.
    pub moment: [f64; 3],
}

/// Beam with a hinge near each column.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct BeamHinge {
    /// ID.
    pub id: String,
    /// Plastic modulus at the hinge.
    pub modulus: f64,
    /// Moment that it reaches.
    pub moment: f64,
    /// In the order given.
    pub actions: Vec<BeamHingeState>,
    /// The worst of them.
    #[serde(default)]
    pub governing: Option<Limit>,
}

/// A [`BeamHinge`] under an action.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct BeamHingeState {
    /// ID of the action.
    pub action: String,
    /// Where the shear of the sway goes with that of the loads.
    pub with_gravity: HingeForces,
    /// At the other end.
    pub against_gravity: HingeForces,
    /// What governs.
    #[serde(default)]
    pub governing: Option<Limit>,
    /// Every limit, with `all_limits`.
    #[serde(default)]
    pub limits: Vec<LimitState>,
}

/// Forces that a hinge sends to the column.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct HingeForces {
    /// At the hinge.
    pub shear: f64,
    /// At the face of the column.
    pub face_shear: f64,
    /// At the face of the column.
    pub face_moment: f64,
    /// At its axis.
    pub axis_moment: f64,
}

/// Columns of a joint against its beams.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ColumnBeam {
    /// ID.
    pub id: String,
    /// In the order given.
    pub actions: Vec<ColumnBeamState>,
    /// The worst of them.
    #[serde(default)]
    pub governing: Option<Limit>,
}

/// A [`ColumnBeam`] under an action.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ColumnBeamState {
    /// ID of the action.
    pub action: String,
    /// Moment of the columns.
    pub columns: f64,
    /// Moment of the beams.
    pub beams: f64,
    /// The first over the second; none without moments in the beams.
    #[serde(default)]
    pub ratio: Option<f64>,
    /// What governs.
    #[serde(default)]
    pub governing: Option<Limit>,
    /// Every limit, with `all_limits`.
    #[serde(default)]
    pub limits: Vec<LimitState>,
}

/// Component of a row of a [`Joint`].
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Component {
    /// At the start, force per displacement.
    pub stiffness: f64,
    /// Force.
    pub strength: f64,
}

impl Scale {
    fn section_size(&self, size: &mut SectionSize) {
        size.area = self.area.from_si(size.area);
        size.shear_area = self.area.from_si(size.shear_area);
        size.centroid = self.length.from_si(size.centroid);
        size.inertia = self.area.from_si(self.area.from_si(size.inertia));
        size.plastic_modulus = self.area.from_si(self.length.from_si(size.plastic_modulus));
    }

    fn lengths<const M: usize>(&self, values: &mut [f64; M]) {
        *values = values.map(|v| self.length.from_si(v));
    }

    fn limits(&self, limits: &mut [LimitState]) {
        for limit in limits {
            let unit = match limit.unit.as_str() {
                // A moment per width has the unit of a force.
                "N" | "N·m/m" => self.force,
                "N/m" => self.per_length,
                "N·m" => self.moment,
                "Pa" => self.stress,
                _ => continue,
            };
            limit.demand = unit.from_si(limit.demand);
            limit.strength = unit.from_si(limit.strength);
            if let Some(body) = &mut limit.body {
                body.area = self.area.from_si(body.area);
                body.full_area = self.area.from_si(body.full_area);
                body.single = self.force.from_si(body.single);
                body.reach = self.length.from_si(body.reach);
                self.lengths(&mut body.eccentricity);
            }
        }
    }

    fn motion(&self, motion: &mut Motion) {
        self.lengths(&mut motion.translation);
    }

    fn point_force(&self, at: &mut PointForce) {
        at.force = at.force.map(|v| self.force.from_si(v));
        at.moment = at.moment.map(|v| self.moment.from_si(v));
        self.lengths(&mut at.at);
    }

    fn prying(&self, state: &mut Prying) {
        for force in [&mut state.prying, &mut state.bolt] {
            *force = self.force.from_si(*force);
        }
        for moment in [&mut state.stem, &mut state.bolt_line] {
            *moment = self.moment.from_si(*moment);
        }
    }

    fn base_plate(&self, plate: &mut BasePlate) {
        for action in &mut plate.actions {
            if let Some(s) = &mut action.state {
                self.motion(&mut s.motion);
                for force in s.anchors.iter_mut().chain([&mut s.compression]) {
                    *force = self.force.from_si(*force);
                }
                if let Some(at) = &mut s.compression_at {
                    self.lengths(at);
                }
                s.peak_pressure = self.stress.from_si(s.peak_pressure);
                s.contact_area = self.area.from_si(s.contact_area);
                // A moment per length is a force.
                for (i, row) in s.stiffness.iter_mut().enumerate() {
                    for (j, value) in row.iter_mut().enumerate() {
                        let unit = match (i, j) {
                            (0, 0) => self.per_length,
                            (0, _) | (_, 0) => self.force,
                            _ => self.moment,
                        };
                        *value = unit.from_si(*value);
                    }
                }
            }
            for side in &mut action.bending {
                side.width = self.length.from_si(side.width);
                side.pressure = self.moment.from_si(side.pressure);
                side.anchors = self.moment.from_si(side.anchors);
                side.shear = self.force.from_si(side.shear);
                side.moment_per_width = self.force.from_si(side.moment_per_width);
            }
            if let Some(bars) = &mut action.reinforcement {
                let forces = bars.bars.iter_mut().chain(&mut bars.shear);
                for force in forces.chain(&mut bars.shear_left) {
                    *force = self.force.from_si(*force);
                }
                bars.offset = bars.offset.map(|v| self.length.from_si(v));
            }
            let shear = action.base_shear.iter_mut().flat_map(|s| {
                let lugs = s.lugs.iter_mut().flatten();
                lugs.chain([&mut s.friction, &mut s.friction_strength])
            });
            let anchors = action.anchor_forces.iter_mut().flat_map(|a| {
                let shear = a.shear.iter_mut().chain([&mut a.tension]);
                shear.chain(&mut a.prying)
            });
            for force in shear.chain(anchors) {
                *force = self.force.from_si(*force);
            }
        }
    }

    fn joint(&self, joint: &mut Joint) {
        for part in joint.components.iter_mut().flatten() {
            part.stiffness = self.per_length.from_si(part.stiffness);
            part.strength = self.force.from_si(part.strength);
        }
        for s in &mut joint.actions {
            let stiffness = [&mut s.initial_stiffness, &mut s.secant_stiffness];
            for moment in [&mut s.strength]
                .into_iter()
                .chain(stiffness)
                .flatten()
                .chain(s.curve.iter_mut().map(|p| &mut p[1]))
            {
                *moment = self.moment.from_si(*moment);
            }
            s.opening = s.opening.map(|v| self.length.from_si(v));
            for force in &mut s.forces {
                *force = self.force.from_si(*force);
            }
        }
    }

    /// Forces that the pieces leave out of what others send.
    fn origins(&self, found: &mut Connections) {
        macro_rules! each {
            ($($list:ident)+) => {$(
                let actions = found.$list.iter_mut().flat_map(|p| &mut p.actions);
                for left in actions.filter_map(|a| a.origin.left_out.as_mut()) {
                    self.section_forces(left);
                }
            )+};
        }
        each!(tees held_bolts end_plates tube_faces yield_lines block_shears whitmore_sections);
        each!(splices shear_plates double_angles joints web_forces column_flanges sections ties);
    }

    fn section_forces(&self, forces: &mut SectionForces) {
        forces.axial = self.force.from_si(forces.axial);
        forces.shear = self.force.from_si(forces.shear);
        forces.moment = self.moment.from_si(forces.moment);
    }

    fn all_limits(&self, found: &mut Connections) {
        macro_rules! each {
            ($($list:ident)+) => {$(
                for piece in &mut found.$list {
                    for action in &mut piece.actions {
                        self.limits(&mut action.limits);
                    }
                }
            )+};
        }
        each!(groups base_plates tees held_bolts end_plates tube_faces yield_lines block_shears);
        each!(whitmore_sections gussets splices shear_plates double_angles panels joints);
        each!(web_forces column_flanges sections ties tube_joints beam_hinges);
        each!(column_beams round_joints);
    }

    pub(super) fn connections(&self, found: &mut Connections) {
        self.all_limits(found);
        self.origins(found);
        let force = |value: &mut f64| *value = self.force.from_si(*value);
        let moment = |value: &mut f64| *value = self.moment.from_si(*value);
        for group in &mut found.groups {
            for (i, row) in group.stiffness.iter_mut().flatten().enumerate() {
                if i < 3 {
                    six(row, self.per_length, self.force);
                } else {
                    six(row, self.force, self.moment);
                }
            }
            for s in &mut group.actions {
                s.bolts.iter_mut().flatten().for_each(force);
                for value in s.welds.iter_mut().flatten().flatten() {
                    *value = self.per_length.from_si(*value);
                }
                if let Some(motion) = &mut s.motion {
                    self.motion(motion);
                }
                if let Some(center) = &mut s.center {
                    self.lengths(center);
                }
            }
        }
        for plate in &mut found.base_plates {
            self.base_plate(plate);
        }
        for tee in &mut found.tees {
            for value in [
                &mut tee.strength,
                &mut tee.flange,
                &mut tee.flange_and_bolt,
                &mut tee.bolt,
            ] {
                force(value);
            }
            tee.stiffness = tee.stiffness.map(|v| self.per_length.from_si(v));
            for s in &mut tee.actions {
                for state in [&mut s.plastic, &mut s.elastic].into_iter().flatten() {
                    self.prying(state);
                }
                s.opening = s.opening.map(|v| self.length.from_si(v));
            }
        }
        for plate in found.held_bolts.iter_mut().chain(&mut found.yield_lines) {
            force(&mut plate.strength);
            plate.effective_length = plate.effective_length.map(|v| self.length.from_si(v));
        }
        for plate in found.end_plates.iter_mut().chain(&mut found.column_flanges) {
            moment(&mut plate.strength);
        }
        for face in &mut found.tube_faces {
            force(&mut face.force);
            face.branch.iter_mut().for_each(force);
            for value in [&mut face.moment_along, &mut face.moment_across] {
                value.iter_mut().for_each(moment);
            }
        }
        for block in &mut found.block_shears {
            force(&mut block.strength);
            for area in [
                &mut block.tension_area,
                &mut block.shear_gross,
                &mut block.shear_net,
            ] {
                *area = self.area.from_si(*area);
            }
        }
        for section in &mut found.whitmore_sections {
            section.width = self.length.from_si(section.width);
            section.spread = self.length.from_si(section.spread);
            section.ends.iter_mut().for_each(|end| self.lengths(end));
            section.strength.iter_mut().for_each(force);
            section.net_strength.iter_mut().for_each(force);
            section.free_length = section.free_length.map(|v| self.length.from_si(v));
            section
                .buckling
                .iter_mut()
                .for_each(|b| force(&mut b.strength));
        }
        for gusset in &mut found.gussets {
            gusset.uniform_length = self.length.from_si(gusset.uniform_length);
            for s in &mut gusset.actions {
                for at in [&mut s.on_beam, &mut s.on_column, &mut s.beam_on_column] {
                    self.point_force(at);
                }
                moment(&mut s.column_moment);
            }
        }
        for s in found.splices.iter_mut().flat_map(|s| &mut s.actions) {
            for value in [
                &mut s.top,
                &mut s.bottom,
                &mut s.web.axial,
                &mut s.web.shear,
            ] {
                force(value);
            }
            moment(&mut s.web.moment);
            s.flanges.iter_mut().for_each(|f| self.section_forces(f));
            s.top_plates.iter_mut().for_each(force);
            s.bottom_plates.iter_mut().for_each(force);
        }
        let plates = found.shear_plates.iter_mut().flat_map(|p| &mut p.actions);
        for value in plates.flat_map(|s| &mut s.faces).flatten().flatten() {
            force(value);
        }
        let plates = found.shear_plates.iter_mut().flat_map(|p| &mut p.actions);
        for s in plates.flat_map(|s| &mut s.sections) {
            force(&mut s.axial);
            force(&mut s.shear);
            moment(&mut s.moment);
            for stress in s.edges.iter_mut().chain([&mut s.shear_stress]) {
                *stress = self.stress.from_si(*stress);
            }
        }
        for s in found.double_angles.iter_mut().flat_map(|a| &mut a.actions) {
            self.point_force(&mut s.web_leg);
            self.point_force(&mut s.support_leg);
        }
        for panel in &mut found.panels {
            force(&mut panel.strength);
            force(&mut panel.stiffness);
            moment(&mut panel.rotational_stiffness);
            for s in &mut panel.actions {
                force(&mut s.shear);
                for plate in &mut s.doublers {
                    force(&mut plate.shear);
                    plate.flow = self.per_length.from_si(plate.flow);
                }
            }
        }
        for joint in &mut found.joints {
            self.joint(joint);
        }
        for section in &mut found.sections {
            let sizes = [Some(&mut section.gross), section.net.as_mut()];
            sizes
                .into_iter()
                .flatten()
                .for_each(|s| self.section_size(s));
            for s in &mut section.actions {
                force(&mut s.axial);
                force(&mut s.shear);
                moment(&mut s.moment);
            }
        }
        for tie in &mut found.ties {
            tie.area = self.area.from_si(tie.area);
            tie.net_area = self.area.from_si(tie.net_area);
            tie.buckling.iter_mut().for_each(|b| force(&mut b.strength));
        }
        for joint in &mut found.tube_joints {
            joint.foot = joint.foot.map(|v| self.length.from_si(v));
            for s in &mut joint.actions {
                s.normal.iter_mut().for_each(force);
                force(&mut s.out_of_balance);
                force(&mut s.along);
                s.face_moment.iter_mut().for_each(moment);
            }
        }
        for s in found.round_joints.iter_mut().flat_map(|j| &mut j.actions) {
            s.normal.iter_mut().for_each(force);
            force(&mut s.along);
        }
        for size in found.layouts.iter_mut().flat_map(|l| &mut l.sizes) {
            size.value = self.length.from_si(size.value);
            size.limit = size.limit.map(|v| self.length.from_si(v));
        }
        for s in found.balances.iter_mut().flat_map(|b| &mut b.actions) {
            s.force.iter_mut().for_each(force);
            s.moment.iter_mut().for_each(moment);
        }
        for hinge in &mut found.beam_hinges {
            hinge.modulus = self.area.from_si(self.length.from_si(hinge.modulus));
            moment(&mut hinge.moment);
            for s in &mut hinge.actions {
                for side in [&mut s.with_gravity, &mut s.against_gravity] {
                    force(&mut side.shear);
                    force(&mut side.face_shear);
                    moment(&mut side.face_moment);
                    moment(&mut side.axis_moment);
                }
            }
        }
        for s in found.column_beams.iter_mut().flat_map(|c| &mut c.actions) {
            moment(&mut s.columns);
            moment(&mut s.beams);
        }
        for web in &mut found.web_forces {
            let own = [
                &mut web.yielding,
                &mut web.crippling,
                &mut web.buckling,
                &mut web.flange_bending,
            ];
            own.into_iter().flatten().for_each(force);
            for s in &mut web.actions {
                force(&mut s.force);
                s.stiffener_force.iter_mut().for_each(force);
            }
        }
    }
}
