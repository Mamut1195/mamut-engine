//! `connections`: pieces of steel connections and base plates, each with its own actions.
//!
//! Here are the input and its checks: the shared geometry and the groups in this file, the plates
//! in [`plates`], what holds a base plate in [`anchorage`], the forces across a
//! member in [`forces`], and the connections that send forces
//! to groups in [`joints`]. [`crate::run`] computes them with `engine-connections`. The method
//! needs no structure.
mod anchorage;
mod balances;
mod forces;
mod hinges;
mod joints;
mod layouts;
mod members;
mod plates;
mod round_joints;
mod sends;
mod tubes;

use crate::analysis_input::Analysis;
use crate::concrete_sections::{unique, within};
use crate::extensions::{nonempty, optional};
use crate::input::{Execution, Object};
use engine_connections::group::{ByAngle, Exponential, Polyline, Response, Slip};
use engine_connections::{Action, Axes, Bolt, Plate, Slot, Weld};
use engine_core::{EResult, EngineError};
use serde::Deserialize;

pub(crate) use anchorage::Holding;
pub(crate) use balances::Balance;
pub(crate) use forces::{ColumnFlange, Web, WebForce, WebStrengths};
pub(crate) use joints::{DoubleAngle, Gusset, Joint, Panel, ShearPlate, Sheared, Splice};
pub(crate) use members::{Checked, Distribution, MemberSection, Resisted, Sized, Tie};
pub(crate) use plates::{
    BasePlate, BlockShear, EndPlate, HeldBolt, PlateMethod, Tee, TubeFace, Turn, Whitmore,
    YieldLine,
};

pub(crate) use hinges::{BeamHinge, ColumnBeam};
pub(crate) use layouts::Layout;
pub(crate) use round_joints::RoundJoint;
pub(crate) use sends::{action, Pair, Sent};
pub(crate) use tubes::{Overlapped, TubeJoint};

/// Pieces of each weld for the instantaneous center.
const WELD_PIECES: usize = 20;

#[derive(Deserialize)]
#[serde(remote = "Self", deny_unknown_fields, default)]
#[derive(Default)]
pub(crate) struct Options {
    /// Whether every action lists all the limits, and not only the one that governs.
    pub all_limits: bool,
    pub groups: Vec<Object<Group>>,
    pub base_plates: Vec<Object<BasePlate>>,
    pub tees: Vec<Object<Tee>>,
    pub held_bolts: Vec<Object<HeldBolt>>,
    pub end_plates: Vec<Object<EndPlate>>,
    pub tube_faces: Vec<Object<TubeFace>>,
    pub yield_lines: Vec<Object<YieldLine>>,
    pub block_shears: Vec<Object<BlockShear>>,
    pub whitmore_sections: Vec<Object<Whitmore>>,
    pub gussets: Vec<Object<Gusset>>,
    pub splices: Vec<Object<Splice>>,
    pub shear_plates: Vec<Object<ShearPlate>>,
    pub double_angles: Vec<Object<DoubleAngle>>,
    pub panels: Vec<Object<Panel>>,
    pub joints: Vec<Object<Joint>>,
    pub web_forces: Vec<Object<WebForce>>,
    pub column_flanges: Vec<Object<ColumnFlange>>,
    pub sections: Vec<Object<MemberSection>>,
    pub ties: Vec<Object<Tie>>,
    pub tube_joints: Vec<Object<TubeJoint>>,
    pub beam_hinges: Vec<Object<BeamHinge>>,
    pub column_beams: Vec<Object<ColumnBeam>>,
    pub round_joints: Vec<Object<RoundJoint>>,
    pub layouts: Vec<Object<Layout>>,
    pub balances: Vec<Object<Balance>>,
    /// What the pieces give to others, which is already among the actions of these.
    #[serde(skip)]
    pub sent: Sent,
}

impl<'de> Deserialize<'de> for Options {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        // The derived one, which only reads.
        let mut options = Self::deserialize(d)?;
        options.deliver();
        Ok(options)
    }
}

/// What every item of the lists has.
pub(crate) trait Piece {
    fn id(&self) -> &String;
    fn actions(&self) -> Vec<&String>;
    /// Values that each action writes, besides its own row.
    fn width(&self) -> usize {
        0
    }
    /// Rows that each action writes in groups.
    fn sends(&self) -> usize {
        0
    }
    fn check(&self, options: &Options) -> EResult<()>;
}

/// The ID and the actions of a type of piece.
macro_rules! named {
    ($($piece:ty),+) => {$(
        impl $piece {
            fn names(&self) -> (&String, Vec<&String>) {
                (&self.id, self.actions.iter().map(|a| &a.0.id).collect())
            }
        }
    )+};
}
use named;

/// Forces and moments that act at the same time, at a point.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Load {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    #[serde(default)]
    force: [f64; 3],
    #[serde(default)]
    moment: [f64; 3],
    #[serde(default)]
    at: [f64; 2],
}

impl Load {
    pub fn action(&self) -> Action {
        Action {
            force: self.force,
            moment: self.moment,
            at: self.at,
        }
    }
}

/// One force in a direction that the piece knows.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Pull {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub force: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Grid {
    /// Along x and y.
    count: [usize; 2],
    spacing: [f64; 2],
    #[serde(default)]
    center: [f64; 2],
    /// From x to the first direction of the grid, rad.
    #[serde(default)]
    angle: f64,
}

/// Places of equal bolts: those of a grid and then the loose ones.
fn places(grid: Option<&Object<Grid>>, points: &[[f64; 2]]) -> EResult<Vec<[f64; 2]>> {
    let mut found = Vec::new();
    if let Some(Object(grid)) = grid {
        let count = grid.count[0].saturating_mul(grid.count[1]);
        if count > crate::MAX_JSON_ARRAY_ITEMS {
            return Err(invalid(format!(
                "`grid` takes up to {} bolts.",
                crate::MAX_JSON_ARRAY_ITEMS
            )));
        }
        let axes = Axes {
            origin: grid.center,
            angle: grid.angle,
        };
        // One row has no spacing across it: any value serves.
        let spacing = [0, 1].map(|i| match grid.count[i] {
            1 if grid.spacing[i] == 0.0 => 1.0,
            _ => grid.spacing[i],
        });
        let bolts = Bolt::grid(grid.count, spacing, 1.0, 1.0)?;
        found.extend(bolts.iter().map(|b| axes.point(b.at)));
    }
    found.extend(points);
    if found.is_empty() {
        return Err(invalid("give a `grid`, `points`, or both."));
    }
    Ok(found)
}

/// Equal holes with their bolts.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Holes {
    #[serde(default, deserialize_with = "optional")]
    grid: Option<Object<Grid>>,
    #[serde(default)]
    points: Vec<[f64; 2]>,
    hole: f64,
    #[serde(default, deserialize_with = "optional")]
    pub slot: Option<Object<SlotInput>>,
}

/// Holes longer than wide: their whole length, m, and its angle from x, rad.
#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SlotInput {
    length: f64,
    #[serde(default)]
    angle: f64,
}

impl SlotInput {
    pub fn slot(&self) -> Slot {
        Slot {
            length: self.length,
            angle: self.angle,
        }
    }
}

impl Holes {
    fn bolts(&self) -> EResult<Vec<Bolt>> {
        let places = places(self.grid.as_ref(), &self.points)?;
        let bolt = |at| Bolt {
            at,
            diameter: self.hole,
            hole: self.hole,
        };
        Ok(places.into_iter().map(bolt).collect())
    }
}

/// A rectangle around the origin, or any outline.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Shape {
    #[serde(default, deserialize_with = "optional")]
    size: Option<[f64; 2]>,
    #[serde(default)]
    outline: Vec<[f64; 2]>,
    thickness: f64,
}

fn plate(size: Option<[f64; 2]>, outline: &[[f64; 2]], thickness: f64) -> EResult<Plate> {
    match (size, outline.is_empty()) {
        (Some(size), true) => Plate::rectangle(size, thickness),
        (None, false) => Plate::new(outline.to_vec(), thickness),
        _ => Err(invalid(
            "a plate needs its `size` or its `outline`, and not both.",
        )),
    }
}

impl Shape {
    fn plate(&self) -> EResult<Plate> {
        plate(self.size, &self.outline, self.thickness)
    }
}

#[derive(Clone, Copy, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum GroupMethod {
    Elastic,
    InstantaneousCenter,
}

/// Bolts and welds that join two parts.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Group {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub method: GroupMethod,
    #[serde(default)]
    pub bolts: Vec<Object<BoltSet>>,
    #[serde(default)]
    pub welds: Vec<Object<WeldSet>>,
    #[serde(default)]
    pub plates: Vec<Object<GroupPlate>>,
    #[serde(default)]
    pub actions: Vec<Object<Load>>,
}

/// Equal bolts.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BoltSet {
    #[serde(default, deserialize_with = "optional")]
    grid: Option<Object<Grid>>,
    #[serde(default)]
    points: Vec<[f64; 2]>,
    diameter: f64,
    #[serde(default, deserialize_with = "optional")]
    hole: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pub stiffness: Option<Object<Stiffness>>,
    #[serde(default, deserialize_with = "optional")]
    pub strength: Option<Object<BoltStrength>>,
    #[serde(default, deserialize_with = "optional")]
    pub slip: Option<Object<SlipInput>>,
    #[serde(default, deserialize_with = "optional")]
    curve: Option<Object<Curve>>,
}

/// Along the plane and along z: N/m for a bolt, and N/m³ for the throat of a weld.
#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Stiffness {
    pub shear: f64,
    pub axial: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BoltStrength {
    #[serde(default, deserialize_with = "optional")]
    pub shear: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pub tension: Option<f64>,
    /// Exponent of the shares; 1 adds them, which is safe.
    #[serde(default = "one")]
    pub interaction: f64,
}

/// Tightened bolt that holds by friction. All of it is written, so that nothing is forgotten.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SlipInput {
    pretension: f64,
    friction: f64,
    surfaces: usize,
    factor: f64,
    loss: f64,
}

impl SlipInput {
    pub fn slip(&self) -> EResult<Slip> {
        Slip::new(
            self.pretension,
            self.friction,
            self.surfaces,
            self.factor,
            self.loss,
        )
    }
}

fn one() -> f64 {
    1.0
}

/// Welds of equal throat along a line of points.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WeldSet {
    path: Vec<[f64; 2]>,
    throat: f64,
    #[serde(default, deserialize_with = "optional")]
    pub stiffness: Option<Object<Stiffness>>,
    /// Stress on the throat, Pa.
    #[serde(default, deserialize_with = "optional")]
    pub strength: Option<f64>,
    /// Metal beside the weld, of each part that it joins.
    #[serde(default)]
    pub base: Vec<Object<BaseMetal>>,
    #[serde(default, deserialize_with = "optional")]
    curve: Option<Object<Curve>>,
    #[serde(default = "weld_pieces")]
    pub pieces: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BaseMetal {
    /// That this line of weld uses, m.
    pub thickness: f64,
    /// Stress that it resists, Pa.
    pub strength: f64,
}

fn weld_pieces() -> usize {
    WELD_PIECES
}

/// Load against deformation: an exponential, some points, or points at several angles.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Curve {
    #[serde(default, deserialize_with = "optional")]
    ultimate: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    rate: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    exponent: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    limit: Option<f64>,
    #[serde(default)]
    points: Vec<[f64; 2]>,
    #[serde(default)]
    angles: Vec<Object<AngleCurve>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AngleCurve {
    angle: f64,
    points: Vec<[f64; 2]>,
}

/// Plate that the bolts of a group push.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GroupPlate {
    #[serde(default, deserialize_with = "optional")]
    size: Option<[f64; 2]>,
    #[serde(default)]
    outline: Vec<[f64; 2]>,
    thickness: f64,
    pub crushing: f64,
    pub tearing: f64,
    #[serde(default, deserialize_with = "optional")]
    pub slot: Option<Object<SlotInput>>,
    /// Whether the actions act on this plate, or it holds the group.
    pub loaded: bool,
}

/// Connectors of a group, one by one.
pub(crate) struct Connectors {
    /// Each set of bolts.
    pub bolts: Vec<Vec<Bolt>>,
    /// Each line of welds.
    pub welds: Vec<Vec<Weld>>,
}

impl Curve {
    fn build(&self) -> EResult<Box<dyn Response>> {
        let shape = [self.ultimate, self.rate, self.exponent, self.limit];
        let given = (
            shape.iter().any(Option::is_some),
            !self.points.is_empty(),
            !self.angles.is_empty(),
        );
        match (given, shape) {
            ((true, false, false), [Some(ultimate), Some(rate), Some(exponent), Some(limit)]) => {
                let curve = Exponential::new(ultimate, rate, exponent, limit)?;
                Ok(Box::new(curve))
            }
            ((false, true, false), _) => Ok(Box::new(Polyline::new(&self.points)?)),
            ((false, false, true), _) => {
                let curves = self.angles.iter();
                let curves = curves.map(|Object(c)| Ok((c.angle, Polyline::new(&c.points)?)));
                Ok(Box::new(ByAngle::new(curves.collect::<EResult<_>>()?)?))
            }
            _ => Err(invalid(
                "`curve` needs `ultimate`, `rate`, `exponent`, and `limit`, or only `points`, or only `angles`.",
            )),
        }
    }
}

impl GroupPlate {
    pub fn plate(&self) -> EResult<Plate> {
        plate(self.size, &self.outline, self.thickness)
    }
}

named!(Group);

impl Group {
    pub fn connectors(&self) -> EResult<Connectors> {
        let bolts = self.bolts.iter().enumerate().map(|(i, Object(set))| {
            let bolts = places(set.grid.as_ref(), &set.points)
                .map_err(within(format!("bolts {i}")))?
                .into_iter()
                .map(|at| Bolt {
                    at,
                    diameter: set.diameter,
                    hole: set.hole.unwrap_or(set.diameter),
                });
            Ok(bolts.collect())
        });
        let welds = self.welds.iter().enumerate().map(|(i, Object(set))| {
            Weld::path(&set.path, set.throat).map_err(within(format!("welds {i}")))
        });
        Ok(Connectors {
            bolts: bolts.collect::<EResult<_>>()?,
            welds: welds.collect::<EResult<_>>()?,
        })
    }

    /// Curves of the sets of bolts, and then of the welds.
    pub fn curves(&self) -> EResult<Vec<Box<dyn Response>>> {
        let bolts = self.bolts.iter().map(|s| &s.0.curve);
        let welds = self.welds.iter().map(|s| &s.0.curve);
        let build = |curve: &Option<Object<Curve>>| match curve {
            Some(Object(curve)) => curve.build(),
            None => Err(invalid(
                "`instantaneous_center` needs the `curve` of every set of bolts and welds.",
            )),
        };
        bolts.chain(welds).map(build).collect()
    }

    /// Whether the input gives the stiffness of the connectors. Without it, the forces are right
    /// only among equal ones.
    pub fn is_stiff(&self) -> bool {
        self.bolts.iter().any(|s| s.0.stiffness.is_some())
            || self.welds.iter().any(|s| s.0.stiffness.is_some())
    }

    fn check_elastic(&self) -> EResult<()> {
        let all = self.bolts.iter().all(|s| s.0.stiffness.is_some())
            && self.welds.iter().all(|s| s.0.stiffness.is_some());
        let equal = self.bolts.is_empty()
            || self.welds.is_empty()
                && self
                    .bolts
                    .windows(2)
                    .all(|s| s[0].0.diameter == s[1].0.diameter);
        if !all && (self.is_stiff() || !equal) {
            return Err(invalid(
                "bolts with welds, or bolts of several diameters, share the load by `stiffness`: give it in every set.",
            ));
        }
        let curves = self.bolts.iter().any(|s| s.0.curve.is_some())
            || self.welds.iter().any(|s| s.0.curve.is_some());
        if curves {
            return Err(invalid(
                "`curve` is for the method `instantaneous_center`; the method `elastic` takes `strength`.",
            ));
        }
        for Object(set) in &self.plates {
            set.plate()?;
        }
        for Object(slip) in self.bolts.iter().filter_map(|s| s.0.slip.as_ref()) {
            slip.slip()?;
        }
        for Object(metal) in self.welds.iter().flat_map(|s| &s.0.base) {
            if !(metal.thickness > 0.0 && metal.strength > 0.0) {
                return Err(invalid(
                    "the `thickness` and `strength` of `base` must be strictly positive.",
                ));
            }
        }
        if !self.plates.is_empty() && self.bolts.iter().any(|s| s.0.hole.is_none()) {
            return Err(invalid("`plates` need the `hole` of every set of bolts."));
        }
        Ok(())
    }

    fn check_center(&self) -> EResult<()> {
        self.curves()?;
        let strengths = self.bolts.iter().any(|s| s.0.strength.is_some())
            || self.welds.iter().any(|s| s.0.strength.is_some());
        let more = self.bolts.iter().any(|s| s.0.slip.is_some())
            || self.welds.iter().any(|s| !s.0.base.is_empty());
        if strengths || more || self.is_stiff() || !self.plates.is_empty() {
            return Err(invalid(
                "with `instantaneous_center`, `curve` has the strength: `strength`, `slip`, `base`, `stiffness`, and `plates` are for `elastic`.",
            ));
        }
        for Object(set) in &self.welds {
            if !(1..=1000).contains(&set.pieces) {
                return Err(invalid("`pieces` goes from 1 to 1000."));
            }
        }
        Ok(())
    }
}

impl Piece for Group {
    fn id(&self) -> &String {
        self.names().0
    }
    fn actions(&self) -> Vec<&String> {
        self.names().1
    }
    fn width(&self) -> usize {
        let one = |s: &Object<BoltSet>| {
            let grid = s.0.grid.as_ref().map_or([0; 2], |g| g.0.count);
            grid[0].saturating_mul(grid[1]) + s.0.points.len()
        };
        let bolts = self.bolts.iter().map(one).fold(0, usize::saturating_add);
        let welds = self.welds.iter().map(|s| 2 * s.0.path.len());
        welds.fold(bolts, usize::saturating_add)
    }
    fn check(&self, _: &Options) -> EResult<()> {
        if self.bolts.is_empty() && self.welds.is_empty() {
            return Err(invalid("it needs `bolts`, `welds`, or both."));
        }
        self.connectors()?;
        match self.method {
            GroupMethod::Elastic => self.check_elastic(),
            GroupMethod::InstantaneousCenter => self.check_center(),
        }
    }
}

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

fn missing(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0003", message)
}

impl Options {
    /// Every piece with the word that names its type in an error.
    fn pieces(&self) -> Vec<(&'static str, &dyn Piece)> {
        fn add<'a, T: Piece>(
            all: &mut Vec<(&'static str, &'a dyn Piece)>,
            name: &'static str,
            list: &'a [Object<T>],
        ) {
            all.extend(list.iter().map(|p| (name, &p.0 as &dyn Piece)));
        }
        let mut all = Vec::new();
        add(&mut all, "group", &self.groups);
        add(&mut all, "base plate", &self.base_plates);
        add(&mut all, "tee", &self.tees);
        add(&mut all, "held bolt", &self.held_bolts);
        add(&mut all, "end plate", &self.end_plates);
        add(&mut all, "tube face", &self.tube_faces);
        add(&mut all, "yield line", &self.yield_lines);
        add(&mut all, "block shear", &self.block_shears);
        add(&mut all, "whitmore section", &self.whitmore_sections);
        add(&mut all, "gusset", &self.gussets);
        add(&mut all, "splice", &self.splices);
        add(&mut all, "shear plate", &self.shear_plates);
        add(&mut all, "double angle", &self.double_angles);
        add(&mut all, "panel", &self.panels);
        add(&mut all, "joint", &self.joints);
        add(&mut all, "web force", &self.web_forces);
        add(&mut all, "column flange", &self.column_flanges);
        add(&mut all, "section", &self.sections);
        add(&mut all, "tie", &self.ties);
        add(&mut all, "tube joint", &self.tube_joints);
        add(&mut all, "beam hinge", &self.beam_hinges);
        add(&mut all, "column and beam", &self.column_beams);
        add(&mut all, "round joint", &self.round_joints);
        add(&mut all, "layout", &self.layouts);
        add(&mut all, "balance", &self.balances);
        all
    }

    /// Place of a group in its list.
    pub fn group(&self, id: &str) -> EResult<usize> {
        let found = self.groups.iter().position(|g| g.0.id == id);
        found.ok_or_else(|| missing(format!("group {id} is missing.")))
    }

    /// Rows that the results will have, for the limit on their memory.
    pub fn rows(&self) -> usize {
        // Each connection can write one more row in each of its groups.
        let widest = self.groups.iter().map(|g| g.0.width()).max().unwrap_or(0);
        let pieces = self.pieces();
        let rows = pieces.iter().map(|(name, piece)| {
            let sent = match *name {
                "gusset" | "splice" | "shear plate" | "double angle" => 2 * (1 + widest / 4),
                _ => piece.sends().saturating_mul(1 + widest / 4),
            };
            // A list of limits has a few for each connector, side, or section.
            let listed = if self.all_limits {
                2 + 2 * (piece.width() + if sent > 0 { widest } else { 0 })
            } else {
                0
            };
            (1 + piece.width() / 4 + sent + listed).saturating_mul(piece.actions().len())
        });
        rows.fold(0, usize::saturating_add)
    }

    pub fn check(&self) -> EResult<()> {
        let pieces = self.pieces();
        if pieces.is_empty() {
            return Err(invalid(
                "it needs at least one piece, as in `groups` or `base_plates`.",
            ));
        }
        // An ID says alone which piece governs, so no two lists repeat it.
        unique("piece", pieces.iter().map(|(_, p)| p.id()))?;
        for (name, piece) in pieces {
            let place = within(format!("{name} {}", piece.id()));
            // Those that others send come last, and keep their IDs.
            let own = piece.actions().len() - self.sent.count(piece.id());
            unique("action", piece.actions().into_iter().take(own)).map_err(&place)?;
            piece.check(self).map_err(&place)?;
        }
        self.sent.check()
    }
}

/// Checks the input. [`crate::run`] then tries the forces that need no search.
pub(crate) fn validate(e: &Execution) -> EResult<Option<&Options>> {
    let Some(Analysis::Connections {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Ok(None);
    };
    if e.has_structure() {
        return Err(invalid(
            "connections requires an empty structural model, cases, and combinations.",
        ));
    }
    options.check().map_err(within("connections".into()))?;
    Ok(Some(options))
}
