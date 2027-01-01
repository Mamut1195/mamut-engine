//! Results of `masonry`, and their units.
use super::Scale;
use engine_core::units::UnitExpression;
use serde::Deserialize;

/// Results of `masonry`, each list in the order given.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryResults {
    /// Walls alone.
    #[serde(default)]
    pub piers: Vec<MasonryPier>,
    /// Walls with openings.
    #[serde(default)]
    pub perforated_walls: Vec<MasonryPerforatedWall>,
    /// Whole buildings.
    #[serde(default)]
    pub buildings: Vec<MasonryBuilding>,
    /// Infills of frames.
    #[serde(default)]
    pub infills: Vec<MasonryInfill>,
    /// Walls that arch.
    #[serde(default)]
    pub arches: Vec<MasonryArch>,
    /// Panels held on their sides.
    #[serde(default)]
    pub panels: Vec<MasonryPanel>,
    /// Walls that bend between floors.
    #[serde(default)]
    pub slender_walls: Vec<MasonrySlenderWall>,
    /// Walls that overturn.
    #[serde(default)]
    pub facades: Vec<MasonryFacade>,
}

/// Facade of `masonry`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryFacade {
    /// ID.
    pub facade: String,
    /// In the order given.
    pub mechanisms: Vec<MasonryMechanism>,
    /// The one that asks most, if some has a demand.
    #[serde(default)]
    pub worst: Option<MasonryWorst>,
}

/// Mechanism of a facade.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryMechanism {
    /// ID.
    pub id: String,
    /// Of its hinge.
    pub height: f64,
    /// Share of the weights that starts it; zero or less, it falls alone.
    pub multiplier: f64,
    /// Share of the weights that takes part.
    pub mass_share: f64,
    /// Up to where it falls, if asked for.
    #[serde(default)]
    pub curve: Vec<MasonryCurvePoint>,
    /// Demand over multiplier; `None` without a demand, or if it falls alone.
    #[serde(default)]
    pub utilization: Option<f64>,
}

/// Point of the curve of a mechanism.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryCurvePoint {
    /// Of the lower block, rad.
    pub turn: f64,
    /// Of the place followed.
    pub displacement: f64,
    /// Share of the weights in balance there.
    pub multiplier: f64,
}

/// Slender wall of `masonry`, per length.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonrySlenderWall {
    /// ID.
    pub wall: String,
    /// The largest one without pressure, with the factor.
    pub compression: f64,
    /// In the order given.
    pub demands: Vec<MasonrySlenderDemand>,
    /// The one that asks most.
    #[serde(default)]
    pub worst: Option<MasonryWorst>,
}

/// Slender wall with one demand.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonrySlenderDemand {
    /// ID of the demand.
    pub id: String,
    /// `None` without equilibrium.
    #[serde(default)]
    pub state: Option<MasonrySlenderState>,
    /// The largest one that it resists with its compression, with the factor.
    #[serde(default)]
    pub pressure: Option<f64>,
    /// What asks more: `compression` or `pressure`.
    pub mode: String,
    /// Demand over strength: up to 1 it resists; `None` when nothing resists.
    #[serde(default)]
    pub utilization: Option<f64>,
}

/// Bent shape of a slender wall.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonrySlenderState {
    /// The largest one.
    pub eccentricity: f64,
    /// Its height.
    pub at: f64,
    /// The largest one.
    pub stress: f64,
}

/// Panel of `masonry`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryPanel {
    /// ID.
    pub panel: String,
    /// That it resists, with its factor.
    pub pressure: f64,
    /// Between its yield lines.
    pub pieces: Vec<MasonryPiece>,
    /// The demand that asks most.
    #[serde(default)]
    pub worst: Option<MasonryWorst>,
}

/// Part of a panel between yield lines.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryPiece {
    /// Side about which it turns: `left`, `right`, `bottom`, or `top`.
    pub side: String,
    /// From the lower left corner of the panel.
    pub corners: Vec<[f64; 2]>,
}

/// Arch of `masonry`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryArch {
    /// ID.
    pub arch: String,
    /// That it resists, with its factor.
    pub pressure: f64,
    /// On its supports per length, without factor.
    pub thrust: f64,
    /// Depth of its contacts.
    pub contact: f64,
    /// In the middle.
    pub deflection: f64,
    /// Whether it snaps through before its contacts crush.
    pub snaps: bool,
    /// The demand that asks most.
    #[serde(default)]
    pub worst: Option<MasonryWorst>,
}

/// Infill of `masonry`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryInfill {
    /// ID.
    pub infill: String,
    /// Length of its diagonal.
    pub diagonal: f64,
    /// Width of the strut.
    pub width: f64,
    /// With the column and with the beam.
    pub contact: [f64; 2],
    /// Horizontal force that moves its top a unit of length.
    pub lateral_stiffness: f64,
    /// Force of each mode.
    pub modes: MasonryStrutModes,
    /// The mode that governs.
    pub mode: String,
    /// Along the diagonal.
    pub strength: f64,
    /// On its frame, if asked for.
    #[serde(default)]
    pub frame: Option<MasonryInfillFrame>,
    /// The demand that asks most.
    #[serde(default)]
    pub worst: Option<MasonryWorst>,
}

/// What the strut of an infill does to its frame.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryInfillFrame {
    /// Along the strut.
    pub force: f64,
    /// Lengths of column and beam that it pushes.
    pub seats: [f64; 2],
    /// On the column.
    pub column: MasonryEndForces,
    /// On the beam.
    pub beam: MasonryEndForces,
}

/// Forces at the ends of a member, the one next to the strut first.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryEndForces {
    /// Shears.
    pub shears: [f64; 2],
    /// Moments.
    pub moments: [f64; 2],
}

/// Force along the diagonal of an infill at which each mode comes, with its factor.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryStrutModes {
    /// Crushing along the diagonal.
    pub compression: f64,
    /// Crushing against the frame.
    pub corner: f64,
    /// Along a bed joint; `None` when friction alone holds it.
    #[serde(default)]
    pub sliding: Option<f64>,
    /// Cracking in the middle.
    pub diagonal: f64,
}

/// Building of `masonry`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryBuilding {
    /// ID.
    pub building: String,
    /// From the lowest up.
    pub stories: Vec<MasonryStory>,
    /// Its pier that asks most.
    #[serde(default)]
    pub governing: Option<MasonryGoverning>,
}

/// Story of a building.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryStory {
    /// Area of its piers over that of its floor, along x and along y.
    pub density: [f64; 2],
    /// Center of stiffness of a rigid floor.
    #[serde(default)]
    pub center: Option<[f64; 2]>,
    /// Torque that turns it 1 rad.
    #[serde(default)]
    pub torsional_stiffness: Option<f64>,
    /// One for each case.
    pub cases: Vec<MasonryStoryCase>,
    /// In the order given.
    pub walls: Vec<MasonryBuildingWall>,
    /// Its pier that asks most.
    #[serde(default)]
    pub governing: Option<MasonryGoverning>,
}

/// Pier that asks most.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryGoverning {
    /// ID of its wall.
    pub wall: String,
    /// Its place, from 0 at the start of the wall.
    pub pier: usize,
    /// Case.
    pub from: String,
    /// Mode.
    pub mode: String,
    /// Shear over strength; `None` when nothing resists.
    #[serde(default)]
    pub utilization: Option<f64>,
    /// In a building, from 0 at the lowest.
    #[serde(default)]
    pub story: Option<usize>,
}

/// Story of a building in one case.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryStoryCase {
    /// Case.
    pub case: String,
    /// Load of its floor and of those above.
    pub force: [f64; 2],
    /// About the center of stiffness of a rigid floor.
    #[serde(default)]
    pub torque: Option<f64>,
    /// Of that center, relative to the floor below.
    #[serde(default)]
    pub displacement: Option<[f64; 2]>,
    /// Of a rigid floor, relative to the one below, rad.
    #[serde(default)]
    pub turn: Option<f64>,
}

/// Wall of a building.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryBuildingWall {
    /// ID.
    pub wall: String,
    /// Force that moves its top a unit of length.
    pub stiffness: f64,
    /// One for each case.
    pub forces: Vec<MasonryWallForces>,
    /// From its start; a solid wall has one.
    pub piers: Vec<MasonryBuildingPier>,
}

/// Pier of a building in the case where it is worst.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryBuildingPier {
    /// Case.
    pub from: String,
    /// Its length.
    pub length: f64,
    /// Heights between which it bends.
    pub between: [f64; 2],
    /// Shear.
    pub shear: f64,
    /// At its base and at its top; negative if it is lifted.
    pub compression: [f64; 2],
    /// At its base and at its top.
    pub moments: [f64; 2],
    /// Shear of each mode.
    pub modes: MasonryModes,
    /// The mode that governs.
    pub mode: String,
    /// The least of the modes.
    pub strength: f64,
    /// Shear that cracks the masonry of a pier with ties or bars, without factor.
    #[serde(default)]
    pub cracking: Option<f64>,
    /// Shear over strength: up to 1 it resists; `None` when nothing resists.
    #[serde(default)]
    pub utilization: Option<f64>,
}

/// Wall of a building in one case, from its start to its end.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryWallForces {
    /// Case.
    pub case: String,
    /// Shear from the displacement of the floor.
    pub direct: f64,
    /// Shear from its turn.
    pub torsion: f64,
    /// The one that is compared.
    pub shear: f64,
    /// At its base.
    pub moment: f64,
    /// That the walls above leave at its top.
    pub moment_above: f64,
    /// Of gravity, at its base and at its top.
    pub compression: [f64; 2],
}

/// Wall with openings of `masonry`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryPerforatedWall {
    /// ID.
    pub wall: String,
    /// Force that moves its top a unit of length.
    pub stiffness: f64,
    /// The same without openings.
    pub solid_stiffness: f64,
    /// From its start.
    pub piers: Vec<MasonryPierSize>,
    /// In the order given.
    pub demands: Vec<MasonryWallDemand>,
}

/// Forces of the piers with one demand.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryWallDemand {
    /// ID of the demand.
    pub id: String,
    /// One for each pier.
    pub piers: Vec<MasonryPierForces>,
}

/// Forces of a pier.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryPierForces {
    /// Shear.
    pub shear: f64,
    /// That the lateral load adds; negative lifts it.
    pub compression: f64,
    /// At its lower and upper ends, positive when each bends it as a fixed end does.
    pub moments: [f64; 2],
}

/// Pier of a wall with openings.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryPierSize {
    /// Its middle along the wall.
    pub center: f64,
    /// Its length.
    pub length: f64,
    /// Heights between which it bends.
    pub between: [f64; 2],
}

/// Wall alone of `masonry`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryPier {
    /// ID.
    pub pier: String,
    /// In the order given.
    pub demands: Vec<MasonryPierDemand>,
    /// The one that asks most, if some has a shear.
    #[serde(default)]
    pub worst: Option<MasonryWorst>,
}

/// Strength of a wall with one demand.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryPierDemand {
    /// ID of the demand.
    pub id: String,
    /// Shear of each mode.
    pub modes: MasonryModes,
    /// The mode that governs.
    pub mode: String,
    /// Strength of that mode.
    pub strength: f64,
    /// Shear that cracks the masonry of a wall with ties or bars, without factor.
    #[serde(default)]
    pub cracking: Option<f64>,
    /// Demand over strength: up to 1 it resists. `None` without a shear, or with a strength of zero.
    #[serde(default)]
    pub utilization: Option<f64>,
}

/// Demand that asks most.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryWorst {
    /// ID of the demand.
    pub from: String,
    /// Mode, where there are several.
    #[serde(default)]
    pub mode: Option<String>,
    /// Demand over strength: up to 1 it resists; `None` when nothing resists.
    #[serde(default)]
    pub utilization: Option<f64>,
}

/// Shear of each mode of failure, with its factor.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryModes {
    /// Along a bed joint.
    pub sliding: f64,
    /// Diagonal cracking.
    pub diagonal: f64,
    /// Crushing of the toe.
    #[serde(default)]
    pub toe_crushing: Option<f64>,
    /// Rocking about the toe.
    #[serde(default)]
    pub rocking: Option<f64>,
    /// Bending of its section with bars.
    #[serde(default)]
    pub flexure: Option<f64>,
}

/// Changes a value, a pair, or a list of them from SI.
pub(super) trait Convert {
    fn convert(&mut self, unit: UnitExpression);
}

impl Convert for f64 {
    fn convert(&mut self, unit: UnitExpression) {
        *self = unit.from_si(*self);
    }
}

impl<T: Convert> Convert for Option<T> {
    fn convert(&mut self, unit: UnitExpression) {
        if let Some(value) = self {
            value.convert(unit);
        }
    }
}

impl<T: Convert> Convert for [T; 2] {
    fn convert(&mut self, unit: UnitExpression) {
        self.iter_mut().for_each(|value| value.convert(unit));
    }
}

impl<T: Convert> Convert for Vec<T> {
    fn convert(&mut self, unit: UnitExpression) {
        self.iter_mut().for_each(|value| value.convert(unit));
    }
}

impl MasonryResults {
    pub(super) fn scale(&mut self, to: &Scale) {
        self.piers.iter_mut().for_each(|part| part.scale(to));
        self.perforated_walls
            .iter_mut()
            .for_each(|part| part.scale(to));
        self.buildings.iter_mut().for_each(|part| part.scale(to));
        self.infills.iter_mut().for_each(|part| part.scale(to));
        self.arches.iter_mut().for_each(|part| part.scale(to));
        self.panels.iter_mut().for_each(|part| part.scale(to));
        self.slender_walls
            .iter_mut()
            .for_each(|part| part.scale(to));
        self.facades.iter_mut().for_each(|part| part.scale(to));
    }
}

impl MasonryFacade {
    fn scale(&mut self, to: &Scale) {
        self.mechanisms.iter_mut().for_each(|part| part.scale(to));
    }
}

impl MasonryMechanism {
    fn scale(&mut self, to: &Scale) {
        self.height.convert(to.length);
        self.curve.iter_mut().for_each(|part| part.scale(to));
    }
}

impl MasonryCurvePoint {
    fn scale(&mut self, to: &Scale) {
        self.displacement.convert(to.length);
    }
}

impl MasonrySlenderWall {
    fn scale(&mut self, to: &Scale) {
        self.compression.convert(to.per_length);
        self.demands.iter_mut().for_each(|part| part.scale(to));
    }
}

impl MasonrySlenderDemand {
    fn scale(&mut self, to: &Scale) {
        self.state.iter_mut().for_each(|part| part.scale(to));
        self.pressure.convert(to.stress);
    }
}

impl MasonrySlenderState {
    fn scale(&mut self, to: &Scale) {
        self.eccentricity.convert(to.length);
        self.at.convert(to.length);
        self.stress.convert(to.stress);
    }
}

impl MasonryPanel {
    fn scale(&mut self, to: &Scale) {
        self.pressure.convert(to.stress);
        self.pieces.iter_mut().for_each(|part| part.scale(to));
    }
}

impl MasonryPiece {
    fn scale(&mut self, to: &Scale) {
        self.corners.convert(to.length);
    }
}

impl MasonryArch {
    fn scale(&mut self, to: &Scale) {
        self.pressure.convert(to.stress);
        self.thrust.convert(to.per_length);
        self.contact.convert(to.length);
        self.deflection.convert(to.length);
    }
}

impl MasonryInfill {
    fn scale(&mut self, to: &Scale) {
        self.diagonal.convert(to.length);
        self.width.convert(to.length);
        self.contact.convert(to.length);
        self.lateral_stiffness.convert(to.per_length);
        self.modes.scale(to);
        self.strength.convert(to.force);
        self.frame.iter_mut().for_each(|part| part.scale(to));
    }
}

impl MasonryInfillFrame {
    fn scale(&mut self, to: &Scale) {
        self.force.convert(to.force);
        self.seats.convert(to.length);
        self.column.scale(to);
        self.beam.scale(to);
    }
}

impl MasonryEndForces {
    fn scale(&mut self, to: &Scale) {
        self.shears.convert(to.force);
        self.moments.convert(to.moment);
    }
}

impl MasonryStrutModes {
    fn scale(&mut self, to: &Scale) {
        self.compression.convert(to.force);
        self.corner.convert(to.force);
        self.sliding.convert(to.force);
        self.diagonal.convert(to.force);
    }
}

impl MasonryBuilding {
    fn scale(&mut self, to: &Scale) {
        self.stories.iter_mut().for_each(|part| part.scale(to));
    }
}

impl MasonryStory {
    fn scale(&mut self, to: &Scale) {
        self.center.convert(to.length);
        self.torsional_stiffness.convert(to.moment);
        self.cases.iter_mut().for_each(|part| part.scale(to));
        self.walls.iter_mut().for_each(|part| part.scale(to));
    }
}

impl MasonryStoryCase {
    fn scale(&mut self, to: &Scale) {
        self.force.convert(to.force);
        self.torque.convert(to.moment);
        self.displacement.convert(to.length);
    }
}

impl MasonryBuildingWall {
    fn scale(&mut self, to: &Scale) {
        self.stiffness.convert(to.per_length);
        self.forces.iter_mut().for_each(|part| part.scale(to));
        self.piers.iter_mut().for_each(|part| part.scale(to));
    }
}

impl MasonryBuildingPier {
    fn scale(&mut self, to: &Scale) {
        self.length.convert(to.length);
        self.between.convert(to.length);
        self.shear.convert(to.force);
        self.compression.convert(to.force);
        self.moments.convert(to.moment);
        self.modes.scale(to);
        self.strength.convert(to.force);
        self.cracking.convert(to.force);
    }
}

impl MasonryWallForces {
    fn scale(&mut self, to: &Scale) {
        self.direct.convert(to.force);
        self.torsion.convert(to.force);
        self.shear.convert(to.force);
        self.moment.convert(to.moment);
        self.moment_above.convert(to.moment);
        self.compression.convert(to.force);
    }
}

impl MasonryPerforatedWall {
    fn scale(&mut self, to: &Scale) {
        self.stiffness.convert(to.per_length);
        self.solid_stiffness.convert(to.per_length);
        self.piers.iter_mut().for_each(|part| part.scale(to));
        self.demands.iter_mut().for_each(|part| part.scale(to));
    }
}

impl MasonryWallDemand {
    fn scale(&mut self, to: &Scale) {
        self.piers.iter_mut().for_each(|part| part.scale(to));
    }
}

impl MasonryPierForces {
    fn scale(&mut self, to: &Scale) {
        self.shear.convert(to.force);
        self.compression.convert(to.force);
        self.moments.convert(to.moment);
    }
}

impl MasonryPierSize {
    fn scale(&mut self, to: &Scale) {
        self.center.convert(to.length);
        self.length.convert(to.length);
        self.between.convert(to.length);
    }
}

impl MasonryPier {
    fn scale(&mut self, to: &Scale) {
        self.demands.iter_mut().for_each(|part| part.scale(to));
    }
}

impl MasonryPierDemand {
    fn scale(&mut self, to: &Scale) {
        self.modes.scale(to);
        self.strength.convert(to.force);
        self.cracking.convert(to.force);
    }
}

impl MasonryModes {
    fn scale(&mut self, to: &Scale) {
        self.sliding.convert(to.force);
        self.diagonal.convert(to.force);
        self.toe_crushing.convert(to.force);
        self.rocking.convert(to.force);
        self.flexure.convert(to.force);
    }
}

/// Masonry of a structure compared with the forces of its analysis.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct MasonryDesign {
    /// Walls, piers, and spandrels, in the order given; a group has one for each story.
    #[serde(default)]
    pub walls: Vec<MasonryWallCheck>,
    /// Diagonals of infills, one for each member.
    #[serde(default)]
    pub struts: Vec<MasonryStrutCheck>,
    /// Vertical ties of several walls, one for each stretch between the ends of their walls.
    #[serde(default)]
    pub shared_ties: Vec<MasonrySharedTie>,
}

/// Vertical tie of several walls. Its forces replace the tension and the compression of the tie
/// in each [`MasonryConfinement`], and not its shears.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonrySharedTie {
    /// Name given.
    pub tie: String,
    /// Global.
    pub ends: [[f64; 3]; 2],
    /// Those that have it there.
    pub walls: Vec<MasonrySharingWall>,
    /// Those of the model that stand in it.
    #[serde(default)]
    pub members: Vec<u32>,
    /// The largest one, if something pulls it.
    #[serde(default)]
    pub tension: Option<MasonrySharedForce>,
    /// The largest one, if something presses it, with all of the struts that land on each end.
    #[serde(default)]
    pub compression: Option<MasonrySharedForce>,
    /// Each case apart, if the design asks for `shared_ties_detail`.
    #[serde(default)]
    pub cases: Vec<MasonrySharedCase>,
}

/// A [`MasonrySharedTie`] in one case, each force at its worst place there.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonrySharedCase {
    /// Case or combination.
    pub from: String,
    /// The largest one, if something pulls it.
    #[serde(default)]
    pub tension: Option<MasonrySharedForce>,
    /// The largest one, if something presses it.
    #[serde(default)]
    pub compression: Option<MasonrySharedForce>,
}

/// Wall of a [`MasonrySharedTie`].
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonrySharingWall {
    /// ID given.
    pub wall: String,
    /// Story, for a group.
    #[serde(default)]
    pub story: Option<String>,
    /// ID of the tie in this wall.
    pub tie: String,
    /// That of its [`MasonryConfinement`], or the one of more cuts of its group, with
    /// `shared_ties_detail`.
    pub state: String,
}

/// Whole force of a tie of several walls: the sum of `walls` and `bars`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonrySharedForce {
    /// Case or combination.
    pub from: String,
    /// `maximum` or `minimum` of a spectrum.
    #[serde(default)]
    pub side: Option<String>,
    /// From 0 at the first of the ends of the tie to 1 at the second.
    pub position: f64,
    /// Its size.
    pub force: f64,
    /// What each wall gives, in their order; zero while it is not cracked.
    pub walls: Vec<f64>,
    /// What makes the axial force of the members count once.
    pub bars: f64,
    /// With a spectrum, the part of the earthquake. `walls` and `bars` are those that act with
    /// `force`.
    #[serde(default)]
    pub seismic: Option<f64>,
    /// Of its section, if some wall gives it.
    #[serde(default)]
    pub strength: Option<f64>,
    /// Force over strength.
    #[serde(default)]
    pub utilization: Option<f64>,
}

/// Wall, pier, or spandrel under its forces.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryWallCheck {
    /// ID given.
    pub wall: String,
    /// Story, for a group.
    #[serde(default)]
    pub story: Option<String>,
    /// The worst place of each check in the plane.
    pub checks: Vec<MasonrySectionCheck>,
    /// The worst of `checks`.
    #[serde(default)]
    pub governing: Option<MasonrySectionCheck>,
    /// The worst state out of the plane, if asked for.
    #[serde(default)]
    pub out_of_plane: Option<MasonryLeaning>,
    /// Largest forces that nothing here compares.
    #[serde(default)]
    pub left_out: Option<MasonryLeftOut>,
    /// Its concrete ties when the masonry cracks, if asked for.
    #[serde(default)]
    pub confinement: Option<MasonryConfinement>,
}

/// Concrete ties of a wall whose masonry cracks. Their forces replace those that the analysis
/// gives to the same ties, which the forces of the wall already include.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryConfinement {
    /// `uncracked`, without forces; `diagonal`, if some case reaches the shear that cracks it; or
    /// `lifted`, if none does but some case pulls the whole wall.
    pub state: String,
    /// The case closest to cracking it along the diagonal, or farthest past it.
    pub cracking: MasonryCracking,
    /// Vertical ties, in the order given.
    #[serde(default)]
    pub ties: Vec<MasonryTie>,
    /// Between each two vertical ties.
    #[serde(default)]
    pub panels: Vec<MasonryTiedPanel>,
}

/// Shear of a wall against the one that cracks its masonry, without factor.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryCracking {
    /// Case or combination.
    pub from: String,
    /// `maximum` or `minimum` of a spectrum.
    #[serde(default)]
    pub side: Option<String>,
    /// x/L, or 0 and 1 at the levels of a story.
    pub position: f64,
    /// Compression there; negative in tension.
    pub compression: f64,
    /// Shear there.
    pub shear: f64,
    /// The one that cracks it with that compression.
    pub strength: f64,
    /// Shear over strength; none when the tension leaves nothing.
    #[serde(default)]
    pub utilization: Option<f64>,
}

/// Vertical tie of a cracked wall.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryTie {
    /// ID given.
    pub tie: String,
    /// The largest one, if something pulls it.
    #[serde(default)]
    pub tension: Option<MasonryTieForce>,
    /// The largest one, if something presses it: with all of the strut that lands on it, so an
    /// upper bound.
    #[serde(default)]
    pub compression: Option<MasonryTieForce>,
    /// Push of a strut on one of its ends.
    pub shear: MasonryTieForce,
}

/// Force of a tie, and where it comes from.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryTieForce {
    /// Case or combination.
    pub from: String,
    /// `maximum` or `minimum` of a spectrum.
    #[serde(default)]
    pub side: Option<String>,
    /// Section of the wall that gives it: x/L, or 0 and 1 at the levels of a story.
    pub position: f64,
    /// Its size.
    pub force: f64,
    /// Of its section, if it has one for this force.
    #[serde(default)]
    pub strength: Option<f64>,
    /// Force over strength.
    #[serde(default)]
    pub utilization: Option<f64>,
}

/// Panel of masonry between two vertical ties, in the case of its largest shear.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryTiedPanel {
    /// Those on its sides.
    pub ties: [String; 2],
    /// Case or combination.
    pub from: String,
    /// `maximum` or `minimum` of a spectrum.
    #[serde(default)]
    pub side: Option<String>,
    /// x/L, or 0 and 1 at the levels of a story.
    pub position: f64,
    /// Its part of the shear of the wall.
    pub shear: f64,
    /// Compression along its diagonal.
    pub strut: f64,
    /// Of the horizontal ties above and below it.
    pub beam_tension: MasonryBeamForce,
    /// Vertical push of the strut on them, beside the vertical tie.
    pub beam_shear: MasonryBeamForce,
}

/// Force of a horizontal tie.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryBeamForce {
    /// Its size.
    pub force: f64,
    /// Of its section, if it has one for this force.
    #[serde(default)]
    pub strength: Option<f64>,
    /// Force over strength.
    #[serde(default)]
    pub utilization: Option<f64>,
}

impl MasonryConfinement {
    fn scale(&mut self, to: &Scale) {
        let crack = &mut self.cracking;
        for value in [
            &mut crack.compression,
            &mut crack.shear,
            &mut crack.strength,
        ] {
            value.convert(to.force);
        }
        for tie in &mut self.ties {
            let forces = tie.tension.iter_mut().chain(&mut tie.compression);
            for own in forces.chain([&mut tie.shear]) {
                own.force.convert(to.force);
                own.strength.convert(to.force);
            }
        }
        for panel in &mut self.panels {
            panel.shear.convert(to.force);
            panel.strut.convert(to.force);
            for own in [&mut panel.beam_tension, &mut panel.beam_shear] {
                own.force.convert(to.force);
                own.strength.convert(to.force);
            }
        }
    }
}

/// A check of one section of a wall in its plane.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonrySectionCheck {
    /// `axial`, `sliding`, `diagonal`, `toe_crushing`, `rocking`, or `flexure`.
    pub check: String,
    /// Case or combination.
    pub from: String,
    /// `maximum` or `minimum` of a spectrum.
    #[serde(default)]
    pub side: Option<String>,
    /// x/L, or 0 and 1 at the levels of a story.
    pub position: f64,
    /// Force of `axial`, `sliding`, and `diagonal`, and moment of the others.
    pub demand: f64,
    /// Its strength, with its factor.
    pub strength: f64,
    /// Demand over strength; none when nothing resists it.
    #[serde(default)]
    pub utilization: Option<f64>,
    /// Compression there, with the tie; negative in tension.
    pub compression: f64,
    /// Shear there.
    pub shear: f64,
    /// Moment there.
    pub moment: f64,
}

/// Wall between two floors that bends out of its plane, per unit length.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryLeaning {
    /// Case or combination.
    pub from: String,
    /// `maximum` or `minimum` of a spectrum, for the upper end.
    #[serde(default)]
    pub side: Option<String>,
    /// Stress over strength; none when the wall falls.
    #[serde(default)]
    pub utilization: Option<f64>,
    /// Force per length.
    pub compression: f64,
    /// Moments per length at the lower and the upper end.
    pub moments: [f64; 2],
    /// Uniform pressure that balances the shears of both ends.
    pub pressure: f64,
    /// Of the compression at both ends, length.
    #[serde(default)]
    pub eccentricities: Option<[f64; 2]>,
    /// Bent shape in equilibrium.
    #[serde(default)]
    pub state: Option<MasonrySlenderState>,
}

/// Largest forces that a [`MasonryWallCheck`] does not compare.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct MasonryLeftOut {
    /// Moment out of the plane.
    pub moment: f64,
    /// Shear out of the plane.
    pub shear: f64,
    /// Torsion.
    pub torsion: f64,
}

/// Member that stands for the diagonal of an infill.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryStrutCheck {
    /// Infill.
    pub infill: String,
    /// Member.
    pub member: u32,
    /// Width of the diagonal.
    pub width: f64,
    /// `compression`, `corner`, `sliding`, or `diagonal`.
    pub mode: String,
    /// Compression that it resists, with its factor.
    pub strength: f64,
    /// E A of the member over that of the diagonal: 1 if the model has its stiffness.
    #[serde(default)]
    pub stiffness_share: Option<f64>,
    /// The case that uses most of the strength.
    pub worst: MasonryStrutUse,
    /// Largest tension, which an infill does not take.
    #[serde(default)]
    pub tension: Option<f64>,
}

/// Compression of a diagonal.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct MasonryStrutUse {
    /// Case or combination.
    pub from: String,
    /// `maximum` or `minimum` of a spectrum.
    #[serde(default)]
    pub side: Option<String>,
    /// Compression.
    pub force: f64,
    /// Over the strength.
    #[serde(default)]
    pub utilization: Option<f64>,
}

impl MasonryDesign {
    pub(super) fn scale(&mut self, to: &super::Scale) {
        let force = |v: &mut f64| *v = to.force.from_si(*v);
        let moment = |v: &mut f64| *v = to.moment.from_si(*v);
        let length = |v: &mut f64| *v = to.length.from_si(*v);
        for wall in &mut self.walls {
            for check in wall.checks.iter_mut().chain(&mut wall.governing) {
                let shears = matches!(check.check.as_str(), "axial" | "sliding" | "diagonal");
                for value in [&mut check.demand, &mut check.strength] {
                    if shears {
                        force(value);
                    } else {
                        moment(value);
                    }
                }
                force(&mut check.compression);
                force(&mut check.shear);
                moment(&mut check.moment);
            }
            if let Some(own) = &mut wall.out_of_plane {
                own.compression = to.per_length.from_si(own.compression);
                // A moment per length is a force.
                own.moments.iter_mut().for_each(force);
                own.pressure = to.stress.from_si(own.pressure);
                own.eccentricities.iter_mut().flatten().for_each(length);
                if let Some(state) = &mut own.state {
                    length(&mut state.eccentricity);
                    length(&mut state.at);
                    state.stress = to.stress.from_si(state.stress);
                }
            }
            if let Some(left) = &mut wall.left_out {
                moment(&mut left.moment);
                force(&mut left.shear);
                moment(&mut left.torsion);
            }
            if let Some(own) = &mut wall.confinement {
                own.scale(to);
            }
        }
        for strut in &mut self.struts {
            length(&mut strut.width);
            force(&mut strut.strength);
            force(&mut strut.worst.force);
            strut.tension.iter_mut().for_each(force);
        }
        for tie in &mut self.shared_ties {
            tie.ends.iter_mut().flatten().for_each(length);
            let cases = tie.cases.iter_mut();
            let cases = cases.flat_map(|c| c.tension.iter_mut().chain(&mut c.compression));
            let whole = tie.tension.iter_mut().chain(&mut tie.compression);
            for own in whole.chain(cases) {
                force(&mut own.force);
                force(&mut own.bars);
                own.walls.iter_mut().for_each(force);
                own.seismic.iter_mut().for_each(force);
                own.strength.iter_mut().for_each(force);
            }
        }
    }
}
