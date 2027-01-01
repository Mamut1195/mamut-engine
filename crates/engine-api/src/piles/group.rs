//! Piles of `piles` under a rigid cap.
use super::single::LateralGround;
use super::{chosen, factor, invalid, missing, Options};
use crate::concrete_sections::{unique, within};
use crate::extensions::{nonempty, optional};
use crate::foundations::positive;
use crate::input::Object;
use engine_core::math;
use engine_core::EResult;
use engine_geo::pile::axial::HeadCurve;
use engine_geo::pile::block::{Block, EquivalentFooting, SpreadLayer};
use engine_geo::pile::cap::{self, Cap, Patch, Point};
use engine_geo::pile::group::{
    self, HeadResponse, HeadStiffness, LateralStiffness, Load, PileForces, Tension,
};
use engine_geo::pile::{bending, capacity::Shaft};
use serde::Deserialize;

const NO_LOAD: Load = Load {
    force: [0.0; 3],
    moment: [0.0; 3],
};

/// Everything but its loads.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Group {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub columns: Vec<Object<Column>>,
    pub heads: Vec<Object<Head>>,
    pub piles: Vec<Object<Member>>,
    #[serde(default, deserialize_with = "optional")]
    pub cap: Option<Object<CapInput>>,
    #[serde(default, deserialize_with = "optional")]
    pub struts: Option<Object<Struts>>,
    #[serde(default, deserialize_with = "optional")]
    pub block: Option<Object<BlockInput>>,
    #[serde(default, deserialize_with = "optional")]
    pub concrete: Option<Object<super::Concrete>>,
}

/// Where the loads act.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Column {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub at: [f64; 3],
    #[serde(default, deserialize_with = "optional")]
    shape: Option<Object<Shape>>,
}

/// Center and shape in plan.
type Plan = (cap::Point, cap::Shape);

/// Either `diameter`, or `size` with its `angle`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Shape {
    #[serde(default, deserialize_with = "optional")]
    pub diameter: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pub size: Option<[f64; 2]>,
    #[serde(default)]
    pub angle: f64,
}

/// Head that several piles share: stiffness, from numbers or from one of `piles`, and strength.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Head {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// Gives, by its curves, the stiffness that has no number here.
    #[serde(default, deserialize_with = "optional")]
    pub pile: Option<String>,
    #[serde(default, deserialize_with = "optional")]
    axial: Option<f64>,
    /// One for both planes, or one for each.
    #[serde(default, deserialize_with = "optional")]
    lateral: Option<Vec<Object<Plane>>>,
    #[serde(default)]
    torsion: f64,
    #[serde(default)]
    pinned: bool,
    /// Of the axial stiffness of `pile`, for the effect of the other piles.
    #[serde(default, deserialize_with = "optional")]
    axial_factor: Option<f64>,
    /// Of the p-y curves of `pile` in each plane.
    #[serde(default, deserialize_with = "optional")]
    p_multipliers: Option<[f64; 2]>,
    /// `same`, `none`, or `separates`.
    tension: String,
    /// One of the capacities of `pile`.
    #[serde(default, deserialize_with = "optional")]
    capacity: Option<String>,
    #[serde(default, deserialize_with = "optional")]
    resisted: Option<Object<Resisted>>,
    #[serde(default, deserialize_with = "optional")]
    shape: Option<Object<Shape>>,
}

/// `V = displacement·y + coupling·y'`, with `y'` the slope down the pile, and the moment that goes
/// with it `coupling·y + rotation·y'`. A long pile in uniform ground has the three positive.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plane {
    displacement: f64,
    #[serde(default)]
    coupling: f64,
    #[serde(default)]
    rotation: f64,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Resisted {
    pub compression: f64,
    #[serde(default, deserialize_with = "optional")]
    pub tension: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Member {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    head: String,
    at: [f64; 3],
    #[serde(default)]
    batter: f64,
    #[serde(default)]
    azimuth: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CapInput {
    pub outline: Vec<Point>,
    /// Of the cap and of the ground on it, Pa.
    #[serde(default)]
    weight: f64,
    /// Height of the middle of its thickness, m.
    #[serde(default, deserialize_with = "optional")]
    pub middle: Option<f64>,
    #[serde(default)]
    pub sections: Vec<Object<Section>>,
    #[serde(default)]
    pub punching: Vec<Object<Punching>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Section {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub point: Point,
    pub normal: Point,
}

/// Around a `column` or a `pile`: at a `distance`, or a `perimeter` of its own.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Punching {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    #[serde(default, deserialize_with = "optional")]
    column: Option<String>,
    #[serde(default, deserialize_with = "optional")]
    pile: Option<String>,
    #[serde(default, deserialize_with = "optional")]
    distance: Option<f64>,
    #[serde(default)]
    rounded: bool,
    #[serde(default, deserialize_with = "optional")]
    perimeter: Option<Vec<Point>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Struts {
    height: f64,
    #[serde(default)]
    spread: f64,
    /// `sides` or `all_pairs`.
    #[serde(default, deserialize_with = "optional")]
    ties: Option<String>,
}

/// The piles and the ground between them as one. Depths are from the ground surface.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BlockInput {
    soil: String,
    size: [f64; 2],
    #[serde(default)]
    top: f64,
    depth: f64,
    #[serde(default, deserialize_with = "optional")]
    pub capacity: Option<Object<BlockCapacity>>,
    #[serde(default, deserialize_with = "optional")]
    pub settlement: Option<Object<BlockSettlement>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BlockCapacity {
    /// Undrained, under the block, Pa.
    strength: f64,
    /// Of the sum of the piles.
    efficiency: f64,
    #[serde(default, deserialize_with = "optional")]
    resistance_factor: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BlockSettlement {
    /// Of the equivalent footing, m.
    depth: f64,
    /// That the block widens at each side per metre down to it.
    spread: f64,
    /// That the pressure widens at each side per metre below it.
    pressure_spread: f64,
    /// Where the ground stops settling, m; the bottom of the soil unless given.
    #[serde(default, deserialize_with = "optional")]
    bottom: Option<f64>,
    /// Loads of service; all without it.
    #[serde(default, deserialize_with = "optional")]
    pub loads: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GroupLoad {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    forces: Vec<Object<ColumnForce>>,
    /// Of the weight of the cap.
    #[serde(default = "one")]
    weight_factor: f64,
}

fn one() -> f64 {
    1.0
}

impl GroupLoad {
    /// Forces and moments that act together, one for each column with its name.
    pub fn new(id: &str, weight_factor: f64, forces: Vec<(Option<String>, Load)>) -> Self {
        let force = |(column, load): (Option<String>, Load)| {
            Object(ColumnForce {
                column,
                force: load.force,
                moment: load.moment,
            })
        };
        Self {
            id: id.into(),
            forces: forces.into_iter().map(force).collect(),
            weight_factor,
        }
    }
}

/// On the cap, in its axes.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ColumnForce {
    /// Needed with several columns.
    #[serde(default, deserialize_with = "optional")]
    column: Option<String>,
    force: [f64; 3],
    #[serde(default)]
    moment: [f64; 3],
}

impl Shape {
    pub fn build(&self) -> EResult<cap::Shape> {
        let shape = match (self.diameter, self.size) {
            (Some(diameter), None) => cap::Shape::Circle { diameter },
            (None, Some(size)) => cap::Shape::Rectangle {
                size,
                angle: self.angle,
            },
            _ => return Err(invalid("a `shape` takes either `diameter` or `size`.")),
        };
        shape.outline([0.0; 2], 0.0, false)?;
        Ok(shape)
    }
}

/// Where the axial stiffness of a head comes from.
enum Axial {
    Number(f64),
    Curve(HeadCurve),
}

enum Lateral<'a> {
    Numbers([LateralStiffness; 2]),
    Curves([bending::Pile<'a>; 2]),
}

/// A head with its curves ready.
pub(crate) struct Model<'a> {
    axial: Axial,
    lateral: Lateral<'a>,
    torsion: f64,
    pinned: bool,
    tension: Tension,
    pub resisted: Option<Resisted>,
}

/// Largest moment along a pile, and its distance from the head.
pub(crate) type Deepest = Option<(f64, f64)>;

impl Head {
    fn uses_curves(&self) -> bool {
        self.pile.is_some() && self.lateral.is_none()
    }

    fn multipliers(&self) -> EResult<[f64; 2]> {
        self.p_multipliers.ok_or_else(|| {
            missing("it needs `lateral`, or `p_multipliers` to take it from `pile`: 1 when the other piles do not weaken the ground.")
        })
    }

    /// p-y curves of its pile, if it needs them.
    pub fn ground(&self, options: &Options) -> EResult<Option<LateralGround>> {
        if self.uses_curves() {
            self.multipliers()?;
        }
        match &self.pile {
            Some(id) if self.uses_curves() => options
                .pile(id)?
                .lateral_ground(options)
                .map(Some)
                .map_err(within(format!("pile {id}"))),
            _ => Ok(None),
        }
    }

    pub fn model<'a>(
        &self,
        options: &Options,
        ground: Option<&'a LateralGround>,
    ) -> EResult<Model<'a>> {
        let pile = self
            .pile
            .as_deref()
            .map(|id| options.pile(id))
            .transpose()?;
        let (axial, tension) = match (self.axial, pile) {
            (Some(number), _) => {
                if self.axial_factor.is_some() {
                    return Err(invalid(
                        "`axial_factor` is for the curve of `pile`; lower `axial` itself.",
                    ));
                }
                (Axial::Number(number), true)
            }
            (None, Some(pile)) => {
                let place = within(format!("pile {}", pile.id));
                let factor = self.axial_factor.ok_or_else(|| {
                    missing(
                        "it needs `axial_factor`: 1 when the other piles do not make it settle.",
                    )
                })?;
                let ground = pile.axial_ground(options).map_err(&place)?;
                let curve = ground
                    .pile(true)
                    .and_then(|p| p.head_curve(factor))
                    .map_err(&place)?;
                let capacity = pile.settlement.as_ref().map(|s| s.0.capacity());
                let pulls = capacity.map(|c| pile.pulls(options, c)).transpose()?;
                (Axial::Curve(curve), pulls.flatten().is_some())
            }
            (None, None) => {
                return Err(missing("it needs `axial`, or a `pile` with `settlement`."))
            }
        };
        let lateral = match (&self.lateral, ground) {
            (Some(planes), _) => {
                if self.p_multipliers.is_some() {
                    return Err(invalid(
                        "`p_multipliers` are for the curves of `pile`; lower `lateral` itself.",
                    ));
                }
                Lateral::Numbers(self.planes(planes)?)
            }
            (None, Some(ground)) => {
                let [first, second] = self.multipliers()?.map(|m| ground.pile(m));
                Lateral::Curves([first?, second?])
            }
            (None, None) => Lateral::Numbers(self.planes(&[])?),
        };
        let tension = match self.tension.as_str() {
            "same" if tension => Tension::Same,
            "same" => {
                return Err(missing(
                    "a head that pulls needs `tension_ratio` in every layer of its pile.",
                ))
            }
            "none" => Tension::Stiffness(0.0),
            "separates" => Tension::Separates,
            _ => return Err(invalid("`tension` must be same, none, or separates.")),
        };
        let resisted = match (&self.capacity, &self.resisted, pile) {
            (None, given, _) => given.as_ref().map(|r| r.0),
            (Some(id), None, Some(pile)) => {
                let capacity = pile.capacity(options, pile.estimate(id)?)?;
                let (compression, tension) = capacity.factored()?;
                Some(Resisted {
                    compression,
                    tension,
                })
            }
            _ => {
                return Err(invalid(
                    "`capacity` is one of its `pile`, and takes the place of `resisted`.",
                ))
            }
        };
        if let Some(r) = resisted {
            if !positive(r.compression) || r.tension.is_some_and(|t| !positive(t)) {
                return Err(invalid("what it resists must be strictly positive."));
            }
        }
        Ok(Model {
            axial,
            lateral,
            torsion: self.torsion,
            pinned: self.pinned,
            tension,
            resisted,
        })
    }

    fn planes(&self, given: &[Object<Plane>]) -> EResult<[LateralStiffness; 2]> {
        let build = |p: &Plane| {
            let plane = LateralStiffness {
                displacement: p.displacement,
                coupling: p.coupling,
                rotation: p.rotation,
            };
            if self.pinned {
                plane.pinned()
            } else {
                Ok(plane)
            }
        };
        let none = Plane {
            displacement: 0.0,
            coupling: 0.0,
            rotation: 0.0,
        };
        match given {
            [] if self.lateral.is_none() => Ok([build(&none)?; 2]),
            [Object(both)] => Ok([build(both)?; 2]),
            [Object(first), Object(second)] => Ok([build(first)?, build(second)?]),
            _ => Err(invalid(
                "`lateral` takes one plane for both, or one for each.",
            )),
        }
    }
}

impl Model<'_> {
    /// Whether its stiffness depends on its movement.
    pub fn changes(&self) -> bool {
        matches!(self.axial, Axial::Curve(_)) || matches!(self.lateral, Lateral::Curves(_))
    }

    /// Whether it holds the cap in compression otherwise than in tension.
    pub fn has_sides(&self) -> bool {
        self.tension != Tension::Same
    }

    /// Stiffness at a movement of the head, or at rest.
    pub fn response(&self, at: Option<&PileForces>) -> EResult<HeadResponse> {
        // A head that does not pull keeps the stiffness that it has when it presses.
        let settlement = at.map_or(0.0, |f| match self.tension {
            Tension::Same => f.settlement,
            _ => f.settlement.max(0.0),
        });
        let axial = match &self.axial {
            Axial::Number(number) => [*number; 2],
            Axial::Curve(curve) => [curve.stiffness(settlement), curve.tangent(settlement)],
        };
        let lateral = match &self.lateral {
            Lateral::Numbers(planes) => [*planes; 2],
            Lateral::Curves(piles) => {
                // Its compression goes with its settlement.
                let at = at.map(|f| PileForces {
                    axial: axial[0] * settlement,
                    ..*f
                });
                let [first, second] = self.states(at.as_ref())?;
                let tangent = |pile: &bending::Pile<'_>, state: &(bending::Bending, _)| {
                    let found = pile.head_stiffness(&state.0, bending::Linearization::Tangent);
                    let found = found.and_then(|k| if self.pinned { k.pinned() } else { Ok(k) });
                    // Without it, the ground is exhausted.
                    found.unwrap_or(state.1)
                };
                let tangents = [tangent(&piles[0], &first), tangent(&piles[1], &second)];
                [[first.1, second.1], tangents]
            }
        };
        let [secant, tangent] = [0, 1].map(|i| HeadStiffness {
            axial: axial[i],
            lateral: lateral[i],
            torsion: self.torsion,
        });
        Ok(HeadResponse { secant, tangent })
    }

    fn states(
        &self,
        at: Option<&PileForces>,
    ) -> EResult<[(bending::Bending, LateralStiffness); 2]> {
        let Lateral::Curves(piles) = &self.lateral else {
            return Err(missing("the head has no curves."));
        };
        let state = |i: usize| {
            let (y, slope) = at.map_or((0.0, 0.0), |f| {
                (f.planes[i].displacement, f.planes[i].slope)
            });
            piles[i]
                .with_compression(at.map_or(0.0, |f| f.axial.max(0.0)))?
                .moved(y, slope, self.pinned)
        };
        Ok([state(0)?, state(1)?])
    }

    /// The pile bent in both planes; `None` without curves.
    pub fn bent(&self, at: &PileForces) -> EResult<Option<[bending::Bending; 2]>> {
        if matches!(self.lateral, Lateral::Numbers(_)) || at.separated {
            return Ok(None);
        }
        Ok(Some(self.states(Some(at))?.map(|(state, _)| state)))
    }

    /// Largest moment along the pile with both planes together; `None` without curves.
    pub fn deepest(&self, at: &PileForces) -> EResult<Deepest> {
        let Some([first, second]) = self.bent(at)? else {
            return Ok(None);
        };
        let mut largest = (0.0, 0.0);
        for (a, b) in first.stations.iter().zip(&second.stations) {
            let moment = math::hypot(a.moment, b.moment);
            if moment > largest.0 {
                largest = (moment, a.depth);
            }
        }
        Ok(Some(largest))
    }
}

impl Group {
    pub fn head(&self, member: &Member) -> EResult<usize> {
        let found = self.heads.iter().position(|h| h.0.id == member.head);
        found.ok_or_else(|| missing(format!("head {} is not in `heads`.", member.head)))
    }

    /// Piles for the group, each with the stiffness of its head at rest.
    pub fn members(&self, models: &[Model<'_>]) -> EResult<Vec<group::Pile>> {
        let member = |Object(m): &Object<Member>| {
            let model = &models[self.head(m)?];
            Ok(group::Pile {
                head: m.at,
                batter: m.batter,
                azimuth: m.azimuth,
                stiffness: model.response(None)?.secant,
                tension: model.tension,
            })
        };
        self.piles.iter().map(member).collect()
    }

    pub fn column(&self, name: Option<&str>) -> EResult<usize> {
        match name {
            Some(id) => {
                let found = self.columns.iter().position(|c| c.0.id == id);
                found.ok_or_else(|| missing(format!("column {id} is not in `columns`.")))
            }
            None if self.columns.len() == 1 => Ok(0),
            None => Err(missing(
                "with several columns, each force needs its `column`.",
            )),
        }
    }

    /// What each column puts on the cap, about its own point.
    fn on_columns(&self, load: &GroupLoad) -> EResult<Vec<Load>> {
        let mut found = vec![NO_LOAD; self.columns.len()];
        for Object(force) in &load.forces {
            let sum = &mut found[self.column(force.column.as_deref())?];
            for i in 0..3 {
                sum.force[i] += force.force[i];
                sum.moment[i] += force.moment[i];
            }
        }
        Ok(found)
    }

    /// Everything on the cap about the origin, with its weight.
    pub fn total(&self, load: &GroupLoad) -> EResult<Load> {
        let mut total = match &self.cap {
            Some(Object(cap)) => {
                let weight = load.weight_factor * cap.weight;
                Cap::new(cap.outline.clone(), weight, vec![])?.out_of_balance([0.0; 3])?
            }
            None => NO_LOAD,
        };
        for (Object(column), own) in self.columns.iter().zip(self.on_columns(load)?) {
            let own = group::at_origin(own, column.at);
            for i in 0..3 {
                total.force[i] += own.force[i];
                total.moment[i] += own.moment[i];
            }
        }
        Ok(total)
    }

    fn shape(&self, shape: Option<&Object<Shape>>, what: &str) -> EResult<cap::Shape> {
        shape
            .ok_or_else(|| missing(format!("{what} needs its `shape`.")))?
            .0
            .build()
    }

    fn head_shape(&self, member: &Member) -> EResult<cap::Shape> {
        let head = &self.heads[self.head(member)?].0;
        self.shape(head.shape.as_ref(), &format!("head {}", head.id))
    }

    /// Center and shape of each pile and of the only column, for the concrete of the struts.
    pub fn strut_shapes(&self) -> EResult<(Vec<Plan>, Plan)> {
        let [Object(column)] = self.columns.as_slice() else {
            return Err(invalid("struts are for a single column."));
        };
        let shape = self.shape(column.shape.as_ref(), &format!("column {}", column.id))?;
        let pile = |Object(member): &Object<Member>| {
            Ok(([member.at[0], member.at[1]], self.head_shape(member)?))
        };
        let piles = self.piles.iter().map(pile).collect::<EResult<_>>()?;
        Ok((piles, ([column.at[0], column.at[1]], shape)))
    }

    /// The cap with its columns and piles, without loads.
    pub fn bare_cap(&self) -> EResult<Cap> {
        let Some(Object(cap)) = &self.cap else {
            return Err(missing("it needs `cap`."));
        };
        let mut patches = Vec::with_capacity(self.columns.len() + self.piles.len());
        let mut add = |at: [f64; 3], shape: cap::Shape| {
            patches.push(Patch {
                center: [at[0], at[1]],
                level: at[2],
                shape,
                load: NO_LOAD,
            });
        };
        for Object(column) in &self.columns {
            let shape = self.shape(column.shape.as_ref(), &format!("column {}", column.id))?;
            add(column.at, shape);
        }
        for Object(member) in &self.piles {
            add(member.at, self.head_shape(member)?);
        }
        Cap::new(cap.outline.clone(), cap.weight, patches)
    }

    /// That cap with the forces of a load and of the piles, in their order.
    pub fn loaded_cap(&self, bare: &Cap, load: &GroupLoad, piles: &[Load]) -> EResult<Cap> {
        let mut loads = self.on_columns(load)?;
        loads.extend(piles);
        let weight = self.cap.as_ref().map_or(0.0, |cap| cap.0.weight);
        bare.with_loads(load.weight_factor * weight, &loads)
    }

    /// Place and shape of what a perimeter goes around.
    pub fn surrounded(
        &self,
        column: Option<&str>,
        pile: Option<&str>,
    ) -> EResult<([f64; 3], Option<&Object<Shape>>)> {
        Ok(match (column, pile) {
            (Some(id), None) => {
                let column = &self.columns[self.column(Some(id))?].0;
                (column.at, column.shape.as_ref())
            }
            (None, Some(id)) => {
                let found = self.piles.iter().find(|p| p.0.id == id);
                let found =
                    found.ok_or_else(|| missing(format!("pile {id} is not in the group.")))?;
                let head = &self.heads[self.head(&found.0)?].0;
                (found.0.at, head.shape.as_ref())
            }
            _ => return Err(invalid("it goes around a `column` or a `pile`.")),
        })
    }

    /// Control perimeter, and the point about which its moments go.
    pub fn perimeter(&self, asked: &Punching) -> EResult<(Vec<Point>, [f64; 3])> {
        let (at, shape) = self.surrounded(asked.column.as_deref(), asked.pile.as_deref())?;
        let outline = match (&asked.perimeter, asked.distance) {
            (Some(points), None) => points.clone(),
            (None, Some(distance)) => self.shape(shape, "a `distance`")?.outline(
                [at[0], at[1]],
                distance,
                asked.rounded,
            )?,
            _ => return Err(invalid("it takes either `distance` or `perimeter`.")),
        };
        Ok((outline, at))
    }

    pub fn struts(&self, asked: &Struts, reactions: &[f64]) -> EResult<cap::Struts> {
        let ties = match asked.ties.as_deref() {
            None | Some("sides") => cap::Ties::Sides,
            Some("all_pairs") => cap::Ties::AllPairs,
            _ => return Err(invalid("`ties` must be sides or all_pairs.")),
        };
        let piles = self.piles.iter().zip(reactions);
        let piles: Vec<_> = piles.map(|(p, r)| ([p.0.at[0], p.0.at[1]], *r)).collect();
        cap::struts(&piles, asked.height, asked.spread, ties)
    }

    pub fn check(&self, options: &Options, loads: &[Object<GroupLoad>]) -> EResult<()> {
        if self.columns.is_empty() {
            return Err(invalid(
                "it needs `columns`: the points where its loads act.",
            ));
        }
        unique("column", self.columns.iter().map(|c| &c.0.id))?;
        unique("head", self.heads.iter().map(|h| &h.0.id))?;
        unique("pile", self.piles.iter().map(|p| &p.0.id))?;
        unique("load", loads.iter().map(|l| &l.0.id))?;
        let grounds = self.grounds(options)?;
        let models = self.models(options, &grounds)?;
        group::Group::new(self.members(&models)?)?;
        for Object(load) in loads {
            let place = within(format!("load {}", load.id));
            self.on_columns(load).map_err(&place)?;
            if load.weight_factor < 0.0 {
                return Err(place(invalid("`weight_factor` cannot be negative.")));
            }
        }
        if let Some(Object(cap)) = &self.cap {
            self.check_cap(cap).map_err(within("cap".into()))?;
        }
        if let Some(Object(struts)) = &self.struts {
            let place = within("struts".into());
            if self.columns.len() != 1 {
                return Err(place(invalid("they are for a single column.")));
            }
            let equal = vec![1.0; self.piles.len()];
            self.struts(struts, &equal).map_err(place)?;
        }
        if let Some(Object(concrete)) = &self.concrete {
            let names: Vec<_> = loads.iter().map(|l| l.0.id.as_str()).collect();
            concrete
                .check(options, self, &names)
                .map_err(within("concrete".into()))?;
        }
        if let Some(Object(block)) = &self.block {
            let place = within("block".into());
            self.check_block(block, options, &models, loads)
                .map_err(place)?;
        }
        Ok(())
    }

    fn check_cap(&self, cap: &CapInput) -> EResult<()> {
        let still = GroupLoad {
            id: String::new(),
            forces: vec![],
            weight_factor: 1.0,
        };
        self.total(&still)?;
        unique("section", cap.sections.iter().map(|s| &s.0.id))?;
        unique("punching", cap.punching.iter().map(|p| &p.0.id))?;
        if cap.sections.is_empty() && cap.punching.is_empty() {
            return Ok(());
        }
        let empty = self.bare_cap()?;
        for Object(section) in &cap.sections {
            let middle = cap.middle.ok_or_else(|| {
                missing("`sections` need `middle`, the height of the middle of the cap.")
            })?;
            empty
                .cut_section(section.point, section.normal, middle)
                .map_err(within(format!("section {}", section.id)))?;
        }
        for Object(punching) in &cap.punching {
            self.perimeter(punching)
                .and_then(|(outline, about)| empty.cut_perimeter(outline, about))
                .map_err(within(format!("punching {}", punching.id)))?;
        }
        Ok(())
    }

    fn check_block(
        &self,
        block: &BlockInput,
        options: &Options,
        models: &[Model<'_>],
        loads: &[Object<GroupLoad>],
    ) -> EResult<()> {
        if block.capacity.is_none() && block.settlement.is_none() {
            return Err(invalid("it needs `capacity`, `settlement`, or both."));
        }
        if !(0.0..block.depth).contains(&block.top)
            || block.depth > options.soil(&block.soil)?.bottom()
        {
            return Err(invalid(
                "`depth` must be below `top` and within the layers of its soil.",
            ));
        }
        self.block_capacity(block, options, models)?;
        if let Some(Object(settlement)) = &block.settlement {
            let place = within("settlement".into());
            chosen(loads, |l| &l.id, settlement.loads.as_deref()).map_err(&place)?;
            settlement.of(block, options, 1.0).map_err(place)?;
        }
        Ok(())
    }

    /// Resistance of the group as the least of its piles and the block, factored; `None` if it was
    /// not asked for.
    pub fn block_capacity(
        &self,
        block: &BlockInput,
        options: &Options,
        models: &[Model<'_>],
    ) -> EResult<Option<engine_geo::pile::block::GroupCapacity>> {
        let Some(Object(data)) = &block.capacity else {
            return Ok(None);
        };
        let mut piles = 0.0;
        for Object(member) in &self.piles {
            let index = self.head(member)?;
            let resisted = models[index].resisted.ok_or_else(|| {
                missing(format!(
                    "head {} needs `capacity` or `resisted`.",
                    self.heads[index].0.id
                ))
            })?;
            piles += resisted.compression;
        }
        let count = self.piles.len();
        let shape = block.shape(0.0);
        let sides: Shaft =
            shape.sides(options.soil(&block.soil)?.sides([block.top, block.depth])?)?;
        let factor = factor(data.resistance_factor, "resistance_factor")?;
        let found = shape.capacity(
            &sides,
            data.strength,
            piles / count as f64,
            count,
            data.efficiency,
        )?;
        let own = factor * found.block;
        Ok(Some(engine_geo::pile::block::GroupCapacity {
            block: own,
            governing: own.min(found.piles),
            ..found
        }))
    }

    /// The curves that its heads need, by head.
    pub fn grounds(&self, options: &Options) -> EResult<Vec<Option<LateralGround>>> {
        let ground = |Object(head): &Object<Head>| {
            head.ground(options)
                .map_err(within(format!("head {}", head.id)))
        };
        self.heads.iter().map(ground).collect()
    }

    pub fn models<'a>(
        &self,
        options: &Options,
        grounds: &'a [Option<LateralGround>],
    ) -> EResult<Vec<Model<'a>>> {
        let heads = self.heads.iter().zip(grounds);
        heads
            .map(|(Object(head), ground)| {
                head.model(options, ground.as_ref())
                    .map_err(within(format!("head {}", head.id)))
            })
            .collect()
    }
}

impl BlockInput {
    /// From a depth to its toe.
    fn shape(&self, top: f64) -> Block {
        let [a, b] = self.size;
        Block {
            width: a.min(b),
            length: a.max(b),
            depth: self.depth - top,
        }
    }
}

impl BlockSettlement {
    /// Under a vertical load, N, m.
    pub fn of(&self, block: &BlockInput, options: &Options, load: f64) -> EResult<f64> {
        let soil = options.soil(&block.soil)?;
        let shape = block.shape(block.top);
        let footing: EquivalentFooting =
            shape.equivalent_footing(self.depth - block.top, self.spread)?;
        let bottom = self.bottom.unwrap_or(soil.bottom());
        if bottom <= self.depth || bottom > soil.bottom() {
            return Err(invalid(
                "`bottom` must be below its `depth` and within the layers of the soil.",
            ));
        }
        let overburden = soil.overburden()?;
        let mut layers = Vec::new();
        for slice in soil.slices([self.depth, bottom]) {
            let name = super::soil::layer_name(slice.index);
            let compressibility = slice.layer.compressibility()?.ok_or_else(|| {
                missing(format!(
                    "{name} is under the equivalent footing and needs `consolidation`; or give the `bottom` over it."
                ))
            })?;
            let [top, end] = slice.depths;
            // Thin enough for the strain of the middle to stand for the layer.
            let count = (10.0 * (end - top) / footing.width).ceil().clamp(1.0, 1e3) as usize;
            let thickness = (end - top) / count as f64;
            for i in 0..count {
                let middle = top + (i as f64 + 0.5) * thickness;
                layers.push(SpreadLayer {
                    thickness,
                    initial_stress: overburden.at(middle)?,
                    compressibility,
                });
            }
        }
        let parts = footing.settlement(load, &layers, self.pressure_spread)?;
        Ok(parts.iter().sum())
    }
}
