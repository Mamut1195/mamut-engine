//! Plates that bend, press, or tear: base plates, T-stubs, yield lines, and holes.
use super::anchorage::{AnchorPrying, AnchorShear, Anchorage, Concrete, Friction, Lug};
use super::forces::{BucklingRule, Web};
use super::members::Axial;
use super::tubes::{Chord, Punching, Walls};
use super::{
    invalid, missing, named, places, Grid, Holes, Load, Object, Options, Piece, Pull, Shape,
};
use crate::concrete_sections::within;
use crate::extensions::{nonempty, optional};
use engine_connections::base_plate::{around, bending, Line};
use engine_connections::block_shear::{block_shear, block_shear_at, Opening, TearStress};
use engine_connections::buckling::{free_lengths, Strut};
use engine_connections::contact::{Anchor, Bearing, Contact};
use engine_connections::tee::{ElasticTee, Tee as Flange};
use engine_connections::tube_joint::Perimeter;
use engine_connections::whitmore::{last_row, whitmore, Whitmore as Section};
use engine_connections::yield_line::{self, plastic_moment, Mechanism, Node};
use engine_connections::Action;
use engine_core::EResult;
use engine_design::steel::MemberStrength;
use serde::Deserialize;

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum PlateMethod {
    /// Compares the elastic pressure and tensions with their strengths.
    Elastic,
    /// Compares the load with the plastic limit of support and anchors.
    Plastic,
}

/// Rigid plate that presses on a support and is held by anchors.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BasePlate {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub method: PlateMethod,
    plate: Object<Shape>,
    /// Pressure per displacement of the support, Pa/m.
    modulus: f64,
    /// Pressure that the support resists, Pa.
    #[serde(default, deserialize_with = "optional")]
    pub strength: Option<f64>,
    #[serde(default)]
    pub(super) anchors: Vec<Object<Anchors>>,
    #[serde(default, deserialize_with = "optional")]
    pub bending: Option<Object<PlateBending>>,
    #[serde(default, deserialize_with = "optional")]
    pub(super) friction: Option<Object<Friction>>,
    #[serde(default)]
    pub(super) lugs: Vec<Object<Lug>>,
    #[serde(default, deserialize_with = "optional")]
    pub(super) concrete: Option<Object<Concrete>>,
    #[serde(default, deserialize_with = "optional")]
    pub(super) anchorage: Option<Object<Anchorage>>,
    #[serde(default)]
    pub actions: Vec<Object<Load>>,
}

/// Equal anchors.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Anchors {
    #[serde(default, deserialize_with = "optional")]
    pub(super) grid: Option<Object<Grid>>,
    #[serde(default)]
    pub(super) points: Vec<[f64; 2]>,
    stiffness: f64,
    #[serde(default, deserialize_with = "optional")]
    pub(super) strength: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pub(super) shear: Option<Object<AnchorShear>>,
    #[serde(default, deserialize_with = "optional")]
    pub(super) prying: Option<Object<AnchorPrying>>,
}

/// Bending of the plate at the four sides of a rectangle around the origin.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PlateBending {
    column: [f64; 2],
    /// Of the plate, Pa.
    #[serde(default, deserialize_with = "optional")]
    pub stress: Option<f64>,
    /// Width of plate that the anchors beyond a side bend, m.
    #[serde(default, deserialize_with = "optional")]
    pub anchor_width: Option<f64>,
}

/// Flange of a T-stub, for one bolt.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Tee {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    arm: f64,
    overhang: f64,
    /// That yield at the stem and at the bolt line, m.
    lengths: [f64; 2],
    thickness: f64,
    stress: f64,
    /// Strength of the bolt, N.
    bolt: f64,
    #[serde(default, deserialize_with = "optional")]
    stiffness: Option<Object<TeeStiffness>>,
    #[serde(default)]
    pub actions: Vec<Object<Pull>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TeeStiffness {
    /// Of the flange, Pa.
    modulus: f64,
    /// Of the bolt, N/m.
    bolt: f64,
}

/// Bolt between a line that holds the plate and a free edge.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HeldBolt {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub arm: f64,
    edge: f64,
    backed: bool,
    thickness: f64,
    stress: f64,
    #[serde(default)]
    pub actions: Vec<Object<Pull>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EndPlate {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    width: f64,
    gage: f64,
    /// Heights of the inner and outer faces of the tension flange, m.
    flange: [f64; 2],
    #[serde(default, deserialize_with = "optional")]
    outer: Option<f64>,
    inner: Vec<f64>,
    #[serde(default, deserialize_with = "optional")]
    stiffener: Option<Object<PlateRib>>,
    thickness: f64,
    stress: f64,
    /// Height of the axis of the beam, m, where the axial force acts.
    #[serde(default, deserialize_with = "optional")]
    pub(super) axis: Option<f64>,
    #[serde(default)]
    pub actions: Vec<Object<Turn>>,
}

/// Plate in line with the web, outside the tension flange.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PlateRib {
    /// Height of the free edge of the end plate, m.
    end: f64,
    /// More rows above `outer`, from the top one down, m.
    #[serde(default)]
    beyond: Vec<f64>,
}

/// A moment, with the axial force of the beam.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Turn {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub moment: f64,
    /// Tension positive, N.
    #[serde(default)]
    axial: f64,
}

impl Turn {
    /// Moment about the center of the compression flange, for the height of the axis of the beam
    /// and of its highest row.
    pub fn about(&self, axis: Option<f64>, top: f64) -> EResult<f64> {
        if self.axial == 0.0 {
            return Ok(self.moment);
        }
        let place = within(format!("action {}", self.id));
        let axis = axis.ok_or_else(|| {
            place(missing(
                "an `axial` force needs `axis`, the height of the axis of the beam.",
            ))
        })?;
        yield_line::moment_with_axial(self.moment, self.axial, axis, top).map_err(place)
    }
}

/// Face of a rectangular tube with a rectangle or a plate welded to it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TubeFace {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    width: f64,
    /// Across and along the tube, m.
    patch: [f64; 2],
    #[serde(default)]
    offset: f64,
    thickness: f64,
    stress: f64,
    /// Whole width of the face, m; `width` and one thickness without it.
    #[serde(default, deserialize_with = "optional")]
    face_width: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pub chord: Option<Object<Chord>>,
    #[serde(default, deserialize_with = "optional")]
    punching: Option<Object<Punching>>,
    #[serde(default, deserialize_with = "optional")]
    branch: Option<Object<Walls>>,
    #[serde(default, deserialize_with = "optional")]
    pub side_walls: Option<Object<Web>>,
    #[serde(default)]
    pub actions: Vec<Object<FaceLoad>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FaceLoad {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    #[serde(default)]
    pub force: f64,
    /// Along and across the tube, N·m.
    #[serde(default)]
    pub moments: [f64; 2],
    /// Of the tube over what it resists, tension positive.
    #[serde(default)]
    pub chord_stress: f64,
}

/// Mechanism of flat pieces that the caller draws.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct YieldLine {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// `[x, y, lift]`; the lift is that for a unit movement of the force.
    nodes: Vec<[f64; 3]>,
    pieces: Vec<Object<Corners>>,
    #[serde(default)]
    fixed: Vec<Object<Side>>,
    thickness: f64,
    stress: f64,
    #[serde(default)]
    pub actions: Vec<Object<Pull>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Corners {
    corners: Vec<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Side {
    corners: [usize; 2],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BlockShear {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    plate: Object<Shape>,
    #[serde(default)]
    holes: Vec<Object<Holes>>,
    /// Inner ends of welds that pull the plate, m.
    #[serde(default)]
    weld_ends: Vec<[f64; 2]>,
    /// In which the bolts push, toward the loaded edge.
    direction: [f64; 2],
    tension: f64,
    shear_net: f64,
    shear_gross: f64,
    #[serde(default)]
    attached: Vec<usize>,
    #[serde(default)]
    pub actions: Vec<Object<Pull>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Whitmore {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    plate: Object<Shape>,
    /// Centers of the bolts, or ends of the welds.
    points: Vec<[f64; 2]>,
    direction: [f64; 2],
    angle: f64,
    #[serde(default, deserialize_with = "optional")]
    stress: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    net: Option<Object<NetRow>>,
    #[serde(default, deserialize_with = "optional")]
    buckling: Option<Object<FreePlate>>,
    #[serde(default)]
    pub actions: Vec<Object<Axial>>,
}

/// Section through the last row of holes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NetRow {
    hole: f64,
    /// Pa.
    stress: f64,
}

/// Plate in front of the section that buckles when it is pushed.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FreePlate {
    /// Edges that hold it.
    #[serde(default)]
    edges: Vec<Object<HeldEdge>>,
    /// In place of `edges`, m.
    #[serde(default, deserialize_with = "optional")]
    length: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    lengths: Option<Lengths>,
    /// Buckling length over the free one.
    factor: f64,
    modulus: f64,
    stress: f64,
    rule: Object<BucklingRule>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HeldEdge {
    ends: [[f64; 2]; 2],
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Lengths {
    /// Of the middle and both ends of the section.
    Mean,
    Middle,
}

/// What a [`Whitmore`] section resists.
pub(crate) struct WhitmoreStrength {
    pub section: Section,
    pub gross: Option<f64>,
    pub net: Option<f64>,
    /// With the free length, m.
    pub buckling: Option<(f64, MemberStrength)>,
}

named!(BasePlate, Tee, HeldBolt, EndPlate, TubeFace, YieldLine, BlockShear, Whitmore);

/// A piece whose actions are pulls: none can push it.
fn check_pulls(actions: &[Object<Pull>]) -> EResult<()> {
    match actions.iter().find(|a| a.0.force < 0.0) {
        Some(Object(action)) => Err(invalid(format!(
            "action {}: `force` cannot be negative; it is the size of the force that this piece resists.",
            action.id
        ))),
        None => Ok(()),
    }
}

/// A piece that resists a moment in one sense.
pub(super) fn check_turns(actions: &[Object<Turn>]) -> EResult<()> {
    match actions.iter().find(|a| a.0.moment < 0.0 && a.0.axial == 0.0) {
        Some(Object(action)) => Err(invalid(format!(
            "action {}: `moment` cannot be negative; for the other sense, measure the rows from the other flange.",
            action.id
        ))),
        None => Ok(()),
    }
}

macro_rules! piece {
    ($type:ty, |$own:ident| $check:block) => {
        impl Piece for $type {
            fn id(&self) -> &String {
                self.names().0
            }
            fn actions(&self) -> Vec<&String> {
                self.names().1
            }
            fn check(&self, _: &Options) -> EResult<()> {
                let $own = self;
                $check
            }
        }
    };
}

impl BasePlate {
    /// The method `plastic` keeps pressure and tensions at their strengths; the method `elastic`
    /// lets them pass.
    pub fn contact(&self) -> EResult<Contact> {
        let caps = self.method == PlateMethod::Plastic;
        let bearing = Bearing {
            modulus: self.modulus,
            limit: self.strength.filter(|_| caps),
        };
        let mut anchors = Vec::new();
        for (i, Object(set)) in self.anchors.iter().enumerate() {
            let places = places(set.grid.as_ref(), &set.points);
            let places = places.map_err(within(format!("anchors {i}")))?;
            anchors.extend(places.into_iter().map(|at| Anchor {
                at,
                stiffness: set.stiffness,
                limit: set.strength.filter(|_| caps),
            }));
        }
        Contact::new(&self.plate.0.plate()?, bearing, anchors)
    }

    /// Strength of each anchor, in the order of the contact.
    pub fn anchor_strengths(&self) -> Vec<Option<f64>> {
        let mut all = Vec::new();
        for Object(set) in &self.anchors {
            let grid = set.grid.as_ref().map_or(0, |g| g.0.count[0] * g.0.count[1]);
            all.resize(all.len() + grid + set.points.len(), set.strength);
        }
        all
    }

    /// Whether each anchor has `prying`, in the order of the contact.
    pub fn anchor_prying(&self) -> Vec<bool> {
        let mut all = Vec::new();
        for Object(set) in &self.anchors {
            let grid = set.grid.as_ref().map_or(0, |g| g.0.count[0] * g.0.count[1]);
            all.resize(all.len() + grid + set.points.len(), set.prying.is_some());
        }
        all
    }

    pub fn thickness(&self) -> f64 {
        self.plate.0.thickness
    }

    /// Stress of the plate in bending.
    pub fn stress(&self) -> Option<f64> {
        self.bending.as_ref().and_then(|b| b.0.stress)
    }
}

impl PlateBending {
    /// Right, left, top, and bottom sides of the column.
    pub fn lines(&self) -> [Line; 4] {
        around(self.column.map(|c| c / 2.0))
    }
}

impl Piece for BasePlate {
    fn id(&self) -> &String {
        self.names().0
    }
    fn actions(&self) -> Vec<&String> {
        self.names().1
    }
    fn width(&self) -> usize {
        let anchors = self.anchors.iter().map(|Object(set)| {
            let grid = set.grid.as_ref().map_or([0; 2], |g| g.0.count);
            grid[0].saturating_mul(grid[1]) + set.points.len()
        });
        let anchors = anchors.fold(20, usize::saturating_add);
        if self.holds() {
            // The forces of each anchor, and about twenty checks.
            anchors.saturating_mul(5).saturating_add(200)
        } else {
            anchors
        }
    }
    fn sends(&self) -> usize {
        self.sent()
    }
    fn check(&self, options: &Options) -> EResult<()> {
        let given = self.anchors.iter().filter_map(|set| set.0.strength);
        for strength in self.strength.into_iter().chain(given) {
            if strength <= 0.0 {
                return Err(invalid(
                    "`strength`, of the support or of the anchors, must be strictly positive.",
                ));
            }
        }
        let contact = self.contact()?;
        let strengths = self.anchor_strengths();
        if self.method == PlateMethod::Plastic
            && (self.strength.is_none() || strengths.iter().any(Option::is_none))
        {
            return Err(missing(
                "the method `plastic` needs the `strength` of the support and of all the `anchors`.",
            ));
        }
        for Object(load) in &self.actions {
            let Action { force, moment, .. } = load.action();
            let sheared = force[0] != 0.0 || force[1] != 0.0;
            if !self.takes_shear() && (sheared || moment[2] != 0.0) {
                return Err(invalid(format!(
                    "action {}: a base plate takes only the force along z and the moments about x and y, unless it has `friction`, `lugs`, or the `shear` of its anchors: give one, or give its shear to a group with the anchors.",
                    load.id
                )));
            }
            if !self.takes_torsion() && moment[2] != 0.0 {
                return Err(invalid(format!(
                    "action {}: only anchors with `shear` take a moment about z.",
                    load.id
                )));
            }
        }
        if let Some(Object(asked)) = &self.bending {
            let rest = contact.state(&Action::out_of_plane(0.0, [0.0; 2], [0.0; 2]))?;
            if asked.column.iter().any(|c| *c < 0.0) {
                return Err(invalid("`bending.column` cannot be negative."));
            }
            for line in asked.lines() {
                bending(&contact, &rest, line)
                    .and_then(|b| b.most_per_width(asked.anchor_width))
                    .map_err(within("bending".into()))?;
            }
            if let Some(stress) = asked.stress {
                plastic_moment(self.thickness(), stress)?;
                // Those with `prying` bend their own part of the plate.
                let whole = self.anchors.iter().any(|set| set.0.prying.is_none());
                if whole && asked.anchor_width.is_none() {
                    return Err(missing(
                        "`bending.stress` with anchors needs `anchor_width`, the width of plate that they bend: over the whole side, the moment would be too small.",
                    ));
                }
            }
        }
        self.check_holding(options)
    }
}

impl Tee {
    pub fn flange(&self) -> EResult<Flange> {
        let moment = plastic_moment(self.thickness, self.stress)?;
        Ok(Flange {
            arm: self.arm,
            overhang: self.overhang,
            stem: moment * self.lengths[0],
            bolt_line: moment * self.lengths[1],
            bolt: self.bolt,
        })
    }

    pub fn elastic(&self) -> EResult<Option<ElasticTee>> {
        let elastic = self.stiffness.as_ref().map(|Object(s)| {
            ElasticTee::flange(
                [self.arm, self.overhang],
                [self.lengths[0], self.thickness],
                s.modulus,
                s.bolt,
            )
        });
        elastic.transpose()
    }
}

piece!(Tee, |own| {
    own.flange()?.strength()?;
    if let Some(elastic) = own.elastic()? {
        elastic.stiffness()?;
    }
    check_pulls(&own.actions)
});

impl HeldBolt {
    pub fn plate(&self) -> yield_line::HeldBolt {
        yield_line::HeldBolt {
            arm: self.arm,
            edge: self.edge,
            backed: self.backed,
        }
    }
    pub fn plastic(&self) -> EResult<f64> {
        plastic_moment(self.thickness, self.stress)
    }
}

piece!(HeldBolt, |own| {
    own.plate().strength(own.plastic()?)?;
    check_pulls(&own.actions)
});

impl EndPlate {
    pub fn plate(&self) -> yield_line::EndPlate {
        yield_line::EndPlate {
            width: self.width,
            gage: self.gage,
            flange: self.flange,
            outer: self.outer,
            rib: self.stiffener.as_ref().map(|Object(own)| yield_line::Rib {
                end: own.end,
                beyond: own.beyond.clone(),
            }),
            inner: self.inner.clone(),
        }
    }
    pub fn plastic(&self) -> EResult<f64> {
        plastic_moment(self.thickness, self.stress)
    }

    /// Moment that an action brings to the plate, N·m.
    pub fn demand(&self, action: &Turn) -> EResult<f64> {
        let beyond = self.stiffener.as_ref().and_then(|s| s.0.beyond.first());
        let top = beyond.or(self.outer.as_ref()).unwrap_or(&self.inner[0]);
        action.about(self.axis, *top)
    }
}

piece!(EndPlate, |own| {
    own.plastic()?;
    let mut turned = own.actions.iter();
    if let Some(Object(action)) = turned.find(|a| a.0.moment < 0.0 && a.0.axial == 0.0) {
        return Err(invalid(format!(
            "action {}: `moment` cannot be negative; for the other sense, give the end plate from the other flange.",
            action.id
        )));
    }
    own.plate().check()?;
    for Object(action) in &own.actions {
        own.demand(action)?;
    }
    Ok(())
});

impl TubeFace {
    pub fn face(&self) -> yield_line::TubeFace {
        yield_line::TubeFace {
            width: self.width,
            patch: self.patch,
            offset: self.offset,
        }
    }
    pub fn plastic(&self) -> EResult<f64> {
        plastic_moment(self.thickness, self.stress)
    }
}

impl TubeFace {
    fn whole(&self) -> f64 {
        self.face_width.unwrap_or(self.width + self.thickness)
    }

    /// Width of the branch over that of the tube.
    pub fn relative_width(&self) -> f64 {
        self.patch[0] / self.whole()
    }

    /// Line around the branch, and the force per length that the face takes there.
    pub fn around(&self) -> EResult<Option<(Perimeter, f64)>> {
        let around = self.punching.as_ref().map(|Object(p)| {
            let perimeter = p.perimeter(self.patch, [self.whole(), self.thickness])?;
            Ok((perimeter, p.stress * self.thickness))
        });
        around.transpose()
    }

    pub fn branch_strength(&self) -> EResult<Option<f64>> {
        let walls = self.branch.as_ref();
        walls
            .map(|Object(w)| w.strength(self.patch, [self.whole(), self.thickness]))
            .transpose()
    }
}

piece!(TubeFace, |own| {
    own.plastic()?;
    if own.whole() < own.width {
        return Err(invalid("`face_width` cannot be less than `width`."));
    }
    own.around()?;
    own.branch_strength()?;
    if let Some(Object(web)) = &own.side_walls {
        web.check().map_err(within("side_walls".into()))?;
    }
    for Object(action) in &own.actions {
        match &own.chord {
            Some(Object(chord)) => {
                chord.factor(action.chord_stress, own.relative_width())?;
            }
            None if action.chord_stress != 0.0 => {
                return Err(missing(format!(
                    "action {}: `chord_stress` needs `chord`, its effect on the face.",
                    action.id
                )))
            }
            None => {}
        }
        let turned = action.moments[0] != 0.0;
        if turned && own.side_walls.as_ref().is_some_and(|w| w.0.bearing <= 0.0) {
            return Err(missing(
                "a moment along the tube needs the `bearing` length of `side_walls`.",
            ));
        }
    }
    // A moment turns the patch along [1] or across [0] the tube.
    for Object(action) in &own.actions {
        for (moment, size) in action.moments.iter().zip([own.patch[1], own.patch[0]]) {
            if *moment != 0.0 && size == 0.0 {
                return Err(invalid(format!(
                    "action {}: a plate has no size to take the moment across its own line; make it zero.",
                    action.id
                )));
            }
        }
    }
    own.face().check()
});

impl YieldLine {
    pub fn strength(&self) -> EResult<f64> {
        let mechanism = Mechanism {
            nodes: self
                .nodes
                .iter()
                .map(|[x, y, lift]| Node {
                    at: [*x, *y],
                    lift: *lift,
                })
                .collect(),
            pieces: self.pieces.iter().map(|p| p.0.corners.clone()).collect(),
            fixed: self.fixed.iter().map(|s| s.0.corners).collect(),
        };
        let work = mechanism.work()?;
        if work <= 0.0 {
            return Err(invalid("no hinge turns: lift some of the `nodes`."));
        }
        Ok(work * plastic_moment(self.thickness, self.stress)?)
    }
}

piece!(YieldLine, |own| {
    own.strength()?;
    check_pulls(&own.actions)
});

impl BlockShear {
    pub fn weakest(&self) -> EResult<engine_connections::block_shear::BlockShear> {
        if self.holes.is_empty() && self.weld_ends.is_empty() {
            return Err(missing("give `holes`, `weld_ends`, or both."));
        }
        let mut bolts = Vec::new();
        for (i, Object(set)) in self.holes.iter().enumerate() {
            bolts.extend(set.bolts().map_err(within(format!("holes {i}")))?);
        }
        let stress = TearStress {
            tension: self.tension,
            shear_net: self.shear_net,
            shear_gross: self.shear_gross,
        };
        let plate = self.plate.0.plate()?;
        if self.weld_ends.is_empty() && self.holes.iter().all(|s| s.0.slot.is_none()) {
            return block_shear(&plate, &bolts, self.direction, stress, &self.attached);
        }
        let mut openings = Vec::with_capacity(bolts.len() + self.weld_ends.len());
        for Object(set) in &self.holes {
            let slot = set.slot.as_ref().map(|Object(s)| s.slot());
            for bolt in set.bolts()? {
                openings.push(Opening::hole(&bolt, slot, self.direction)?);
            }
        }
        openings.extend(self.weld_ends.iter().map(|at| Opening::weld_end(*at)));
        block_shear_at(&plate, &openings, self.direction, stress, &self.attached)
    }
}

piece!(BlockShear, |own| {
    own.weakest()?;
    check_pulls(&own.actions)
});

impl Whitmore {
    /// Whether it takes a push.
    pub fn buckles(&self) -> bool {
        self.buckling.is_some()
    }

    pub fn strength(&self) -> EResult<WhitmoreStrength> {
        let plate = self.plate.0.plate()?;
        let section = whitmore(&plate, &self.points, self.direction, self.angle)?;
        let gross = self.stress.map(|s| section.strength(&plate, s));
        let net = self.net.as_ref().map(|Object(net)| {
            if !(net.hole > 0.0 && net.stress > 0.0) {
                return Err(invalid(
                    "the `hole` and `stress` of `net` must be strictly positive.",
                ));
            }
            let holes = last_row(&self.points, self.direction, net.hole / 10.0)?;
            let width = section.width - holes as f64 * net.hole;
            if width <= 0.0 {
                return Err(invalid("the holes of the last row leave no section."));
            }
            Ok(width * plate.thickness() * net.stress)
        });
        let buckling = self.buckling.as_ref().map(|Object(own)| {
            let free = own.free_length(&section, self.direction)?;
            let strip = Strut::strip([section.width, plate.thickness()], own.factor * free);
            let found = strip.strength([own.modulus, own.stress], &own.rule.0.build())?;
            Ok((free, found))
        });
        Ok(WhitmoreStrength {
            gross: gross.transpose()?,
            net: net.transpose()?,
            buckling: buckling.transpose()?,
            section,
        })
    }
}

impl FreePlate {
    fn free_length(&self, section: &Section, direction: [f64; 2]) -> EResult<f64> {
        match (self.length, self.edges.is_empty(), self.lengths) {
            (Some(length), true, None) => Ok(length),
            (None, false, Some(which)) => {
                let edges: Vec<_> = self.edges.iter().map(|e| e.0.ends).collect();
                let [a, middle, b] = free_lengths(section, direction, &edges)?;
                let middle = middle.ok_or_else(|| {
                    invalid("no edge of `buckling` is in front of the middle of the section; check the `direction` and the `edges`.")
                })?;
                Ok(match which {
                    Lengths::Middle => middle,
                    Lengths::Mean => {
                        let found = [a, Some(middle), b];
                        let count = found.iter().flatten().count() as f64;
                        found.iter().flatten().sum::<f64>() / count
                    }
                })
            }
            _ => Err(invalid(
                "`buckling` of a section needs its free `length`, or the `edges` that hold the plate and which `lengths` count, `mean` or `middle`.",
            )),
        }
    }
}

piece!(Whitmore, |own| {
    own.strength()?;
    let compared = own.stress.is_some() || own.net.is_some() || own.buckling.is_some();
    if !compared && !own.actions.is_empty() {
        return Err(missing(
            "`actions` need the `stress` that the plate resists.",
        ));
    }
    let pushed = own.actions.iter().find(|a| a.0.force < 0.0);
    match pushed.filter(|_| own.buckling.is_none()) {
        Some(Object(action)) => Err(invalid(format!(
            "action {}: `force` can be negative, a push, only with `buckling`; without it, give the size of the pull.",
            action.id
        ))),
        None => Ok(()),
    }
});
