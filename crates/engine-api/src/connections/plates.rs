//! Plates that bend, press, or tear: base plates, T-stubs, yield lines, and holes.
use super::{
    invalid, missing, named, places, Grid, Holes, Load, Object, Options, Piece, Pull, Shape,
};
use crate::concrete_sections::within;
use crate::extensions::{nonempty, optional};
use engine_connections::base_plate::{around, bending, Line};
use engine_connections::block_shear::{block_shear, TearStress};
use engine_connections::contact::{Anchor, Bearing, Contact};
use engine_connections::tee::{ElasticTee, Tee as Flange};
use engine_connections::whitmore::{whitmore, Whitmore as Section};
use engine_connections::yield_line::{self, plastic_moment, Mechanism, Node};
use engine_connections::Action;
use engine_core::EResult;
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
    anchors: Vec<Object<Anchors>>,
    #[serde(default, deserialize_with = "optional")]
    pub bending: Option<Object<PlateBending>>,
    #[serde(default)]
    pub actions: Vec<Object<Load>>,
}

/// Equal anchors.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Anchors {
    #[serde(default, deserialize_with = "optional")]
    grid: Option<Object<Grid>>,
    #[serde(default)]
    points: Vec<[f64; 2]>,
    stiffness: f64,
    #[serde(default, deserialize_with = "optional")]
    strength: Option<f64>,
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
    thickness: f64,
    stress: f64,
    #[serde(default)]
    pub actions: Vec<Object<Turn>>,
}

/// A moment.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Turn {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub moment: f64,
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
    holes: Vec<Object<Holes>>,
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
    #[serde(default)]
    pub actions: Vec<Object<Pull>>,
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

    pub fn thickness(&self) -> f64 {
        self.plate.0.thickness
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
        anchors.fold(20, usize::saturating_add)
    }
    fn check(&self, _: &Options) -> EResult<()> {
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
            if force[0] != 0.0 || force[1] != 0.0 || moment[2] != 0.0 {
                return Err(invalid(format!(
                    "action {}: a base plate takes only the force along z and the moments about x and y; give its shear to a group with the anchors.",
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
                if !strengths.is_empty() && asked.anchor_width.is_none() {
                    return Err(missing(
                        "`bending.stress` with anchors needs `anchor_width`, the width of plate that they bend: over the whole side, the moment would be too small.",
                    ));
                }
            }
        }
        Ok(())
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
            inner: self.inner.clone(),
        }
    }
    pub fn plastic(&self) -> EResult<f64> {
        plastic_moment(self.thickness, self.stress)
    }
}

piece!(EndPlate, |own| {
    own.plastic()?;
    if let Some(Object(action)) = own.actions.iter().find(|a| a.0.moment < 0.0) {
        return Err(invalid(format!(
            "action {}: `moment` cannot be negative; for the other sense, give the end plate from the other flange.",
            action.id
        )));
    }
    own.plate().check()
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

piece!(TubeFace, |own| {
    own.plastic()?;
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
        block_shear(&plate, &bolts, self.direction, stress, &self.attached)
    }
}

piece!(BlockShear, |own| {
    own.weakest()?;
    check_pulls(&own.actions)
});

impl Whitmore {
    /// The section, and what it resists if there is a stress.
    pub fn section(&self) -> EResult<(Section, Option<f64>)> {
        let plate = self.plate.0.plate()?;
        let section = whitmore(&plate, &self.points, self.direction, self.angle)?;
        let strength = self.stress.map(|s| section.strength(&plate, s));
        Ok((section, strength.transpose()?))
    }
}

piece!(Whitmore, |own| {
    own.section()?;
    if own.stress.is_none() && !own.actions.is_empty() {
        return Err(missing(
            "`actions` need the `stress` that the plate resists.",
        ));
    }
    check_pulls(&own.actions)
});
