//! Input of `stagedConstruction`: materials that age, tendons, stages, and combinations.
//!
//! [`crate::run::staged`] builds the parts and calls `engine_analysis::stages`.
use crate::analysis_input::{Analysis, CaseFactor};
use crate::concrete_line;
use crate::extensions::optional;
use crate::input::{string_enum, Component, Execution, Object};
use engine_analysis::stages::{Ageing, Creep, CreepTerm, Curve, Growth, Placement};
use engine_core::math;
use engine_core::{EResult, EngineError, NodeId};
use engine_loads::tendon::{self, Path, Piece, Relaxation, Shape};
use serde::Deserialize;
use std::collections::BTreeSet;

/// Steps between two stages when the input does not say it: with five decades of time, the
/// relaxation of an imposed movement stays within 1 % of a fine integration.
const STEPS: usize = 20;
/// Chords of each piece of a tendon by default.
const CHORDS: usize = 8;
/// Most steps in all the run: creep adds the past of each one.
const MAX_STEPS: usize = 20_000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Options {
    pub stages: Vec<Object<Stage>>,
    #[serde(default)]
    pub materials: Vec<Object<Material>>,
    #[serde(default)]
    pub tendons: Vec<Object<Tendon>>,
    #[serde(default)]
    pub combinations: Vec<Object<Combination>>,
    #[serde(default, deserialize_with = "optional")]
    pub steps: Option<usize>,
    #[serde(default, deserialize_with = "optional")]
    pub member_parts: Option<usize>,
    #[serde(default)]
    pub changes: bool,
    #[serde(default)]
    pub second_order: bool,
    #[serde(default, deserialize_with = "optional")]
    pub shortening: Option<Object<Shortening>>,
}

string_enum!(Position { Design => "design", Deformed => "deformed" });

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Stage {
    pub id: String,
    #[serde(default)]
    pub time: f64,
    /// Members, springs, and shells.
    #[serde(default)]
    pub add: Vec<u32>,
    #[serde(default)]
    pub remove: Vec<u32>,
    #[serde(default, deserialize_with = "optional")]
    pub age: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    position: Option<Position>,
    #[serde(default)]
    pub add_supports: Vec<String>,
    #[serde(default)]
    pub remove_supports: Vec<String>,
    #[serde(default)]
    pub loads: Vec<Object<Load>>,
    #[serde(default)]
    pub settlements: Vec<Object<Settlement>>,
    #[serde(default)]
    pub tendons: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Load {
    pub case: String,
    #[serde(default = "one")]
    pub factor: f64,
    #[serde(default)]
    pub only_new: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Settlement {
    pub node: u32,
    pub dof: Component,
    pub value: f64,
}

/// Creep, shrinkage, and modulus of some parts.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Material {
    pub id: String,
    pub parts: Vec<u32>,
    #[serde(default, deserialize_with = "optional")]
    modulus: Option<Object<CurveInput>>,
    #[serde(default, deserialize_with = "optional")]
    creep: Option<Object<CreepInput>>,
    #[serde(default, deserialize_with = "optional")]
    shrinkage: Option<Object<CurveInput>>,
    #[serde(default, deserialize_with = "optional")]
    ageing_coefficient: Option<f64>,
}

/// One of its three forms: a table, an exponential, or a growth.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CurveInput {
    #[serde(default, deserialize_with = "optional")]
    points: Option<Vec<[f64; 2]>>,
    #[serde(default, deserialize_with = "optional")]
    exponential: Option<Object<Exponential>>,
    #[serde(default, deserialize_with = "optional")]
    growth: Option<Object<Grown>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Exponential {
    rate: f64,
    reference: f64,
    power: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Grown {
    #[serde(rename = "final")]
    last: f64,
    start: f64,
    delay: f64,
    #[serde(default = "one")]
    power: f64,
    #[serde(default = "one")]
    exponent: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreepInput {
    #[serde(default)]
    terms: Vec<Object<Term>>,
    #[serde(default, deserialize_with = "optional")]
    table: Option<Object<Table>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Term {
    factor: f64,
    #[serde(default)]
    age_shift: f64,
    #[serde(default)]
    age_power: f64,
    delay: f64,
    #[serde(default = "one")]
    power: f64,
    #[serde(default = "one")]
    exponent: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Table {
    ages: Vec<f64>,
    durations: Vec<f64>,
    values: Vec<Vec<f64>>,
}

fn one() -> f64 {
    1.0
}

fn yes() -> bool {
    true
}

/// Tendon on a straight line of members, or over shells from a point to another.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Tendon {
    pub id: String,
    #[serde(default)]
    pub members: Vec<u32>,
    #[serde(default)]
    pub shells: Vec<u32>,
    #[serde(default, deserialize_with = "optional")]
    pub from_point: Option<[f64; 3]>,
    #[serde(default, deserialize_with = "optional")]
    pub to_point: Option<[f64; 3]>,
    #[serde(default)]
    pub start: [f64; 2],
    pub pieces: Vec<Object<PieceInput>>,
    pub area: f64,
    pub modulus: f64,
    #[serde(default, deserialize_with = "optional")]
    pub force: Option<f64>,
    #[serde(default)]
    pub jacking: Vec<Object<Jacking>>,
    #[serde(default)]
    pub friction: f64,
    #[serde(default)]
    pub wobble: f64,
    #[serde(default = "yes")]
    pub bonded: bool,
    #[serde(default)]
    pub pretensioned: bool,
    #[serde(default, deserialize_with = "optional")]
    relaxation: Option<Object<RelaxationInput>>,
    #[serde(default, deserialize_with = "optional")]
    pub chords: Option<usize>,
}

/// Straight without `middle` or `joint`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PieceInput {
    to: f64,
    offset: [f64; 2],
    #[serde(default, deserialize_with = "optional")]
    middle: Option<[f64; 2]>,
    #[serde(default, deserialize_with = "optional")]
    joint: Option<f64>,
}

string_enum!(EndInput { Start => "start", Finish => "finish" });

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Jacking {
    end: EndInput,
    force: f64,
    #[serde(default)]
    slip: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RelaxationInput {
    reference: f64,
    #[serde(default, deserialize_with = "optional")]
    table: Option<Object<LossTable>>,
    #[serde(default, deserialize_with = "optional")]
    power: Option<Object<LossPower>>,
    #[serde(default, deserialize_with = "optional")]
    logarithmic: Option<Object<LossLogarithmic>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LossTable {
    ratios: Vec<f64>,
    times: Vec<f64>,
    values: Vec<Vec<f64>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LossPower {
    factor: f64,
    rate: f64,
    time: f64,
    power: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LossLogarithmic {
    time: f64,
    divisor: f64,
    threshold: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Combination {
    pub id: String,
    pub stage: String,
    #[serde(default = "one")]
    pub factor: f64,
    #[serde(default = "one")]
    pub prestress_factor: f64,
    #[serde(default)]
    pub loads: Vec<Object<CaseFactor>>,
    #[serde(default = "yes")]
    pub primary: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Shortening {
    pub stage: String,
    pub reference: String,
    pub columns: Vec<Object<Column>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Column {
    pub id: String,
    pub nodes: Vec<u32>,
}

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new(
        "ENG-E-0010",
        format!("stagedConstruction: {}", message.into()),
    )
}

/// Only one of the forms of a field.
fn single<T>(what: &str, forms: impl IntoIterator<Item = Option<T>>) -> EResult<T> {
    let mut given = forms.into_iter().flatten();
    match (given.next(), given.next()) {
        (Some(form), None) => Ok(form),
        _ => Err(invalid(format!("{what} needs exactly one of its forms."))),
    }
}

impl CurveInput {
    fn curve(&self, what: &str) -> EResult<Curve> {
        single(
            what,
            [
                self.points.clone().map(Curve::Table),
                self.exponential
                    .as_ref()
                    .map(|Object(e)| Curve::Exponential {
                        rate: e.rate,
                        reference: e.reference,
                        power: e.power,
                    }),
                self.growth.as_ref().map(|Object(g)| Curve::Growth {
                    final_value: g.last,
                    start: g.start,
                    growth: Growth {
                        delay: g.delay,
                        power: g.power,
                        exponent: g.exponent,
                    },
                }),
            ],
        )
    }
}

impl Material {
    fn ageing(&self) -> EResult<Ageing> {
        let curve = |input: &Option<Object<CurveInput>>, what: &str| -> EResult<Option<Curve>> {
            let input = input.as_ref();
            input
                .map(|Object(c)| c.curve(&format!("{what} of material {}", self.id)))
                .transpose()
        };
        let creep = |Object(c): &Object<CreepInput>| {
            let term = |Object(t): &Object<Term>| CreepTerm {
                factor: t.factor,
                shift: t.age_shift,
                power: t.age_power,
                growth: Growth {
                    delay: t.delay,
                    power: t.power,
                    exponent: t.exponent,
                },
            };
            single(
                &format!("creep of material {}", self.id),
                [
                    (!c.terms.is_empty()).then(|| Creep::Terms(c.terms.iter().map(term).collect())),
                    c.table.as_ref().map(|Object(t)| Creep::Table {
                        ages: t.ages.clone(),
                        durations: t.durations.clone(),
                        values: t.values.clone(),
                    }),
                ],
            )
        };
        let ageing = Ageing {
            modulus: curve(&self.modulus, "modulus")?,
            creep: self.creep.as_ref().map(creep).transpose()?,
            shrinkage: curve(&self.shrinkage, "shrinkage")?,
            coefficient: self.ageing_coefficient,
        };
        ageing.check().map_err(|mut e| {
            e.message = format!("Material {}: {}", self.id, e.message);
            e
        })?;
        Ok(ageing)
    }
}

impl Tendon {
    fn path(&self) -> EResult<Path> {
        let piece = |Object(p): &Object<PieceInput>| -> EResult<Piece> {
            let shape = match (p.middle, p.joint) {
                (None, None) => Shape::Line,
                (Some(middle), None) => Shape::Parabola { middle },
                (None, Some(joint)) => Shape::Smooth { joint },
                _ => {
                    return Err(self.wrong("a piece takes `middle` or `joint`, not both."));
                }
            };
            Ok(Piece {
                to: p.to,
                offset: p.offset,
                shape,
            })
        };
        Ok(Path {
            start: self.start,
            pieces: self.pieces.iter().map(piece).collect::<EResult<_>>()?,
        })
    }

    fn wrong(&self, message: impl std::fmt::Display) -> EngineError {
        invalid(format!("tendon {}: {message}", self.id))
    }

    fn relaxation(&self) -> EResult<Option<Relaxation>> {
        let Some(Object(r)) = &self.relaxation else {
            return Ok(None);
        };
        let reference = r.reference;
        let found = single(
            &format!("relaxation of tendon {}", self.id),
            [
                r.table.as_ref().map(|Object(t)| Relaxation::Table {
                    reference,
                    ratios: t.ratios.clone(),
                    times: t.times.clone(),
                    values: t.values.clone(),
                }),
                r.power.as_ref().map(|Object(p)| Relaxation::Power {
                    reference,
                    factor: p.factor,
                    rate: p.rate,
                    time: p.time,
                    power: p.power,
                }),
                r.logarithmic
                    .as_ref()
                    .map(|Object(l)| Relaxation::Logarithmic {
                        reference,
                        time: l.time,
                        divisor: l.divisor,
                        threshold: l.threshold,
                    }),
            ],
        )?;
        found.check()?;
        Ok(Some(found))
    }
}

/// A tendon ready for the analysis, and what stressing it did.
pub(crate) struct Stressed {
    pub tendon: engine_analysis::stages::Tendon,
    /// Distance of both ends of each chord along the line.
    pub places: Vec<[f64; 2]>,
    /// Extension at the jacks; none with a given force.
    pub elongation: Option<f64>,
}

/// Whether a member ages or holds a tendon, which the springs of its ends do not follow.
pub(crate) fn stays_whole(e: &Execution, id: u32) -> bool {
    let Some(Analysis::Staged { options: Object(o) }) = e.analyses.first() else {
        return false;
    };
    let ages = o.materials.iter().any(|m| m.0.parts.contains(&id));
    ages || o.tendons.iter().any(|t| t.0.members.contains(&id))
}

/// Straight line that a path follows, and where it leaves each part.
struct Guide {
    origin: [f64; 3],
    axes: [[f64; 3]; 3],
    length: f64,
    /// Part, and the interval of the line that it covers; empty for shells.
    spans: Vec<(u32, [f64; 2])>,
}

impl Guide {
    fn point(&self, [x, y, z]: [f64; 3]) -> [f64; 3] {
        let [a, b, c] = self.axes;
        [0, 1, 2].map(|i| self.origin[i] + x * a[i] + y * b[i] + z * c[i])
    }

    /// Coordinates in plan of a point: along the line and to its side.
    fn plan(&self, point: [f64; 3]) -> [f64; 2] {
        let d = [0, 1, 2].map(|i| point[i] - self.origin[i]);
        [0, 1].map(|i| concrete_line::dot(d, self.axes[i]))
    }
}

/// Whether a point of the plan is inside a polygon that turns to either side.
fn inside(corners: &[[f64; 2]], p: [f64; 2]) -> bool {
    let sides = (0..corners.len()).map(|i| {
        let (a, b) = (corners[i], corners[(i + 1) % corners.len()]);
        (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
    });
    let sides: Vec<f64> = sides.collect();
    sides.iter().all(|s| *s >= 0.0) || sides.iter().all(|s| *s <= 0.0)
}

impl Tendon {
    fn guide(&self, e: &Execution) -> EResult<Guide> {
        match (self.members.is_empty(), self.shells.is_empty()) {
            (false, true) => {
                if self.from_point.is_some() || self.to_point.is_some() {
                    return Err(self.wrong(
                        "`from_point` and `to_point` are for shells: members give the line.",
                    ));
                }
                let line = concrete_line::line(e, &self.members).map_err(|mut error| {
                    error.message = format!("Tendon {}: {}", self.id, error.message);
                    error
                })?;
                let first = line.places[0].index;
                Ok(Guide {
                    origin: concrete_line::ends(e, first)?[0],
                    axes: concrete_line::axes(e, first)?,
                    length: line.length,
                    spans: line.places.iter().map(|p| (p.id, [p.from, p.to])).collect(),
                })
            }
            (true, false) => {
                let (Some(from), Some(to)) = (self.from_point, self.to_point) else {
                    return Err(self.wrong("over shells it needs `from_point` and `to_point`."));
                };
                let along = [0, 1, 2].map(|i| to[i] - from[i]);
                let (x, length) = concrete_line::unit(along);
                if !(length > 0.0 && length.is_finite()) || x[2].abs() > 1e-6 {
                    return Err(self.wrong(
                        "`from_point` and `to_point` need the same Z: `offset` gives the height of the tendon.",
                    ));
                }
                let z = [0.0, 0.0, 1.0];
                Ok(Guide {
                    origin: from,
                    axes: [x, concrete_line::cross(z, x), z],
                    length,
                    spans: vec![],
                })
            }
            _ => Err(self.wrong("give either `members` or `shells`.")),
        }
    }

    pub fn build(&self, e: &Execution) -> EResult<Stressed> {
        let guide = self.guide(e)?;
        let path = self.path()?;
        let near = 1e-6 * guide.length;
        if (path.length() - guide.length).abs() > near {
            return Err(self.wrong(format!(
                "its last piece ends at {} m and its line at {} m: they must be the same.",
                path.length(),
                guide.length
            )));
        }
        let parts = self.chords.unwrap_or(CHORDS);
        if !(1..=200).contains(&parts) {
            return Err(self.wrong("`chords` goes from 1 to 200."));
        }
        let mut plans: Vec<(u32, Vec<[f64; 2]>)> = Vec::new();
        for &id in &self.shells {
            let shell = e.shells.iter().find(|s| s.id == id);
            let shell = shell.ok_or_else(|| self.wrong(format!("shell {id} is missing.")))?;
            let corner = |n: &u32| -> EResult<[f64; 2]> {
                let node = e.model.nodes.iter().find(|m| m.id == NodeId(*n));
                let node = node.ok_or_else(|| self.wrong(format!("node {n} is missing.")))?;
                Ok(guide.plan(node.coordinates))
            };
            plans.push((id, shell.nodes.iter().map(corner).collect::<EResult<_>>()?));
        }
        let mut cuts: Vec<f64> = guide.spans.iter().map(|s| s.1[1]).collect();
        if !plans.is_empty() {
            for chord in path.chords(4 * parts, &[])? {
                let [a, b] = chord.ends;
                for (_, corners) in &plans {
                    for i in 0..corners.len() {
                        let (p, q) = (corners[i], corners[(i + 1) % corners.len()]);
                        // Where the chord and the side cross in plan.
                        let (d, s) = ([b[0] - a[0], b[1] - a[1]], [q[0] - p[0], q[1] - p[1]]);
                        let det = d[0] * s[1] - d[1] * s[0];
                        let w = [p[0] - a[0], p[1] - a[1]];
                        let size = math::hypot(d[0], d[1]) * math::hypot(s[0], s[1]);
                        if det.abs() > 1e-9 * size {
                            let t = (w[0] * s[1] - w[1] * s[0]) / det;
                            let u = (w[0] * d[1] - w[1] * d[0]) / det;
                            if (0.0..=1.0).contains(&t) && (-1e-9..=1.0 + 1e-9).contains(&u) {
                                cuts.push(a[0] + t * d[0]);
                            }
                        }
                    }
                }
            }
            cuts.sort_by(f64::total_cmp);
            cuts.dedup_by(|a, b| *a - *b < near);
        }
        let chords = path.chords(parts, &cuts)?;
        let (forces, elongation) = match (self.force, self.jacking.is_empty()) {
            (Some(force), true) => {
                if force.is_nan() || force <= 0.0 {
                    return Err(self.wrong("`force` must be positive."));
                }
                (vec![force; chords.len()], None)
            }
            (None, false) => {
                if self.pretensioned {
                    return Err(self.wrong(
                        "a pretensioned tendon has a `force` before its transfer, without jacking.",
                    ));
                }
                let friction = tendon::Friction {
                    curvature: self.friction,
                    wobble: self.wobble,
                    stiffness: self.area * self.modulus,
                };
                let jacking = self.jacking.iter().map(|Object(j)| tendon::Jacking {
                    end: match j.end {
                        EndInput::Start => tendon::End::Start,
                        EndInput::Finish => tendon::End::Finish,
                    },
                    force: j.force,
                    slip: j.slip,
                });
                let done = tendon::stress(&chords, &friction, &jacking.collect::<Vec<_>>())
                    .map_err(|e| self.wrong(e.message))?;
                let mean = done.forces.iter().map(|f| (f[0] + f[1]) / 2.0);
                (mean.collect(), Some(done.elongation))
            }
            _ => return Err(self.wrong("give either `force` or `jacking`.")),
        };
        let mut segments = Vec::with_capacity(chords.len());
        for (chord, force) in chords.iter().zip(forces) {
            let [a, b] = chord.ends;
            let middle = (a[0] + b[0]) / 2.0;
            let part = if plans.is_empty() {
                let holds = |s: &&(u32, [f64; 2])| s.1[0] <= middle && middle <= s.1[1];
                guide.spans.iter().find(holds).map(|s| s.0)
            } else {
                let p = [middle, (a[1] + b[1]) / 2.0];
                plans.iter().find(|s| inside(&s.1, p)).map(|s| s.0)
            };
            let part = part.ok_or_else(|| {
                self.wrong(format!(
                    "at {middle} m it is over none of its members or shells."
                ))
            })?;
            segments.push(engine_analysis::stages::Segment {
                part: engine_core::MemberId(part),
                ends: [guide.point(a), guide.point(b)],
                force,
            });
        }
        Ok(Stressed {
            tendon: engine_analysis::stages::Tendon {
                id: self.id.clone(),
                segments,
                area: self.area,
                modulus: self.modulus,
                bonded: self.bonded,
                pretensioned: self.pretensioned,
                relaxation: self.relaxation()?,
            },
            places: chords
                .iter()
                .map(|c| [c.ends[0][0], c.ends[1][0]])
                .collect(),
            elongation,
        })
    }
}

fn position(list: &[impl AsRef<str>], id: &str, what: &str) -> EResult<usize> {
    let found = list.iter().position(|v| v.as_ref() == id);
    found.ok_or_else(|| {
        EngineError::new(
            "ENG-E-0003",
            format!("stagedConstruction: {what} {id} does not exist."),
        )
    })
}

impl Options {
    /// A member can buckle between its nodes, which one part does not see well.
    pub fn member_parts(&self) -> Option<usize> {
        self.member_parts.or(self.second_order.then_some(2))
    }

    pub fn steps(&self) -> usize {
        let adjusted = |Object(m): &Object<Material>| m.ageing_coefficient.is_some();
        let one = self.materials.is_empty() || self.materials.iter().any(adjusted);
        self.steps.unwrap_or(if one { 1 } else { STEPS })
    }

    /// Stages with their results, with and without their change, and combinations.
    pub fn cases(&self) -> usize {
        let each = if self.changes { 2 } else { 1 };
        self.stages
            .len()
            .saturating_mul(each)
            .saturating_add(self.combinations.len())
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        let stages = self.stages.iter().map(|s| s.0.id.as_str());
        stages.chain(self.combinations.iter().map(|c| c.0.id.as_str()))
    }

    pub fn ageing(&self) -> EResult<Vec<Ageing>> {
        self.materials.iter().map(|Object(m)| m.ageing()).collect()
    }

    pub fn stages(&self, e: &Execution) -> EResult<Vec<engine_analysis::stages::Stage>> {
        use engine_analysis::stages::StageLoad;
        let cases: Vec<_> = e.model.cases.iter().map(|c| c.name.as_str()).collect();
        let tendons: Vec<_> = self.tendons.iter().map(|t| t.0.id.as_str()).collect();
        let stage = |Object(s): &Object<Stage>| -> EResult<_> {
            Ok(engine_analysis::stages::Stage {
                id: s.id.clone(),
                time: s.time,
                add: s.add.iter().map(|id| engine_core::MemberId(*id)).collect(),
                remove: s
                    .remove
                    .iter()
                    .map(|id| engine_core::MemberId(*id))
                    .collect(),
                age: s.age,
                placement: match s.position {
                    Some(Position::Deformed) => Placement::Deformed,
                    _ => Placement::Design,
                },
                add_supports: s.add_supports.clone(),
                remove_supports: s.remove_supports.clone(),
                loads: s
                    .loads
                    .iter()
                    .map(|Object(l)| {
                        Ok(StageLoad {
                            case: position(&cases, &l.case, "case")?,
                            factor: l.factor,
                            only_new: l.only_new,
                        })
                    })
                    .collect::<EResult<_>>()?,
                settlements: s
                    .settlements
                    .iter()
                    .map(|Object(s)| engine_assembly::PrescribedDof {
                        node: NodeId(s.node),
                        dof: s.dof.dof(),
                        value: s.value,
                    })
                    .collect(),
                tendons: s
                    .tendons
                    .iter()
                    .map(|id| position(&tendons, id, "tendon"))
                    .collect::<EResult<_>>()?,
            })
        };
        self.stages.iter().map(stage).collect()
    }

    pub fn combinations(
        &self,
        e: &Execution,
    ) -> EResult<Vec<engine_analysis::stages::Combination>> {
        let cases: Vec<_> = e.model.cases.iter().map(|c| c.name.as_str()).collect();
        let combination = |Object(c): &Object<Combination>| {
            let loads = c.loads.iter();
            Ok(engine_analysis::stages::Combination {
                id: c.id.clone(),
                stage: self.stage(&c.stage)?,
                factor: c.factor,
                prestress_factor: c.prestress_factor,
                loads: loads
                    .map(|Object(l)| Ok((position(&cases, &l.case, "case")?, l.factor)))
                    .collect::<EResult<_>>()?,
                primary: c.primary,
            })
        };
        self.combinations.iter().map(combination).collect()
    }

    pub fn stage(&self, id: &str) -> EResult<usize> {
        let ids: Vec<_> = self.stages.iter().map(|s| s.0.id.as_str()).collect();
        position(&ids, id, "stage")
    }
}

/// Rejects what the analysis would only find when it starts.
pub(crate) fn validate(e: &Execution) -> EResult<()> {
    let Some(Analysis::Staged { options: Object(o) }) = e.analyses.first() else {
        return Ok(());
    };
    if o.stages.is_empty() {
        return Err(invalid("it needs at least one stage."));
    }
    if !e.model.combinations.is_empty() {
        return Err(invalid(
            "a combination needs the structure of a stage: give it in `combinations` of its options.",
        ));
    }
    if !e.prescribed.is_empty() {
        return Err(invalid(
            "a settlement happens at a time: give it in `settlements` of a stage instead of `prescribed`.",
        ));
    }
    let steps = o.steps().saturating_mul(o.stages.len());
    if o.steps() == 0 || steps > MAX_STEPS {
        return Err(invalid(format!(
            "`steps` by the number of stages goes from 1 to {MAX_STEPS}."
        )));
    }
    let mut names = BTreeSet::new();
    let ids = o.names().map(|n| ("stage or combination", n));
    let ids = ids.chain(o.materials.iter().map(|m| ("material", m.0.id.as_str())));
    for (what, id) in ids.chain(o.tendons.iter().map(|t| ("tendon", t.0.id.as_str()))) {
        if id.is_empty() || !names.insert((what, id)) {
            return Err(EngineError::new(
                "ENG-E-0002",
                format!("stagedConstruction: {what} «{id}» is repeated or empty."),
            ));
        }
    }
    let known: BTreeSet<u32> = e
        .model
        .members
        .iter()
        .map(|m| m.id.0)
        .chain(e.springs.iter().map(|s| s.id))
        .chain(e.shells.iter().map(|s| s.id))
        .collect();
    let mut aged = BTreeSet::new();
    let missing = |id: &u32| {
        EngineError::new(
            "ENG-E-0003",
            format!("stagedConstruction: part {id} is not a member, spring, or shell."),
        )
    };
    let bedded: BTreeSet<u32> = e
        .shell_beds
        .iter()
        .flat_map(|b| b.shells.iter().copied())
        .collect();
    for Object(m) in &o.materials {
        for id in &m.parts {
            if !known.contains(id) {
                return Err(missing(id));
            }
            if !aged.insert(*id) {
                return Err(invalid(format!("part {id} has two materials that age.")));
            }
            if e.springs.iter().any(|s| s.id == *id) || bedded.contains(id) {
                return Err(invalid(format!(
                    "part {id} is a spring or rests on a bed, which do not creep with the concrete: hold the slab with springs that are not in the material."
                )));
            }
        }
    }
    for Object(s) in &o.stages {
        if let Some(id) = s.add.iter().chain(&s.remove).find(|id| !known.contains(id)) {
            return Err(missing(id));
        }
    }
    if e.springs.iter().any(|s| s.kind == "spring.nonlinear")
        || e.elements.iter().any(|b| crate::fibers::is(&b.kind))
    {
        return Err(EngineError::new(
            "ENG-E-0013",
            "stagedConstruction needs linear members and springs.",
        ));
    }
    o.ageing()?;
    o.stages(e)?;
    o.combinations(e)?;
    if let Some(Object(s)) = &o.shortening {
        o.stage(&s.stage)?;
        let ids: Vec<_> = s.columns.iter().map(|c| c.0.id.as_str()).collect();
        position(&ids, &s.reference, "column")?;
    }
    for Object(t) in &o.tendons {
        t.build(e)?;
    }
    Ok(())
}
