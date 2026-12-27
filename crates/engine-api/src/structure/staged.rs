//! `stagedConstruction` of a [`Structure`].
use super::{si, Structure};
use crate::{AnalysisFault, Dimension, Results};
use engine_core::Dof;
use serde_json::{json, Value};

/// Options of [`Structure::staged_construction`]; `..Default::default()` leaves the rest.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StagedOptions {
    /// In order of time.
    pub stages: Vec<ConstructionStage>,
    /// What ages; the rest is elastic.
    pub materials: Vec<AgeingMaterial>,
    /// Prestressing tendons.
    pub tendons: Vec<StagedTendon>,
    /// Loads that act together with a stage without staying.
    pub combinations: Vec<StageCombination>,
    /// Steps of creep between two stages; `None` is 20.
    pub steps: Option<usize>,
    /// Parts in which each member is divided inside: 1, 2, 4, or 8. A tendon needs several.
    /// `None` is 1, or 2 with `second_order`.
    pub member_parts: Option<usize>,
    /// Whether each stage also has what it changes.
    pub changes: bool,
    /// Whether the forces accumulated at each moment act on the displaced structure: the axial
    /// ones and, in members in space, also moments, shears, and torsion, with the warping of
    /// [`Structure::profile_section`] and the place of [`crate::MemberOptions::load_point`].
    pub second_order: bool,
    /// Shortening of columns until a stage.
    pub shortening: Option<ShorteningOptions>,
}

/// Instant where parts appear or go, loads act, supports settle, and tendons are stressed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConstructionStage {
    /// Identifier, for [`Results::case`].
    pub id: String,
    /// When, in the unit of time of all the ages, such as days.
    pub time: f64,
    /// Members, springs, and shells that appear, without stress.
    pub add: Vec<u32>,
    /// Those that go and leave their forces on the rest.
    pub remove: Vec<u32>,
    /// Age of those that appear; [`AgeingMaterial::parts`] need it.
    pub age: Option<f64>,
    /// New nodes prolong the deformed structure instead of starting at their design position.
    pub deformed: bool,
    /// Supports that start to hold. One that no stage adds holds from the start.
    pub add_supports: Vec<String>,
    /// Supports that go.
    pub remove_supports: Vec<String>,
    /// Loads that start to act.
    pub loads: Vec<StageLoad>,
    /// Movements of supported nodes, length or rad.
    pub settlements: Vec<(u32, Dof, f64)>,
    /// Tendons that are stressed together.
    pub tendons: Vec<String>,
}

/// Case that acts from a stage on.
#[derive(Clone, Debug, PartialEq)]
pub struct StageLoad {
    /// Its name.
    pub case: String,
    /// What multiplies it.
    pub factor: f64,
    /// Only on what appears in the stage, as own weight.
    pub only_new: bool,
}

/// Value by age.
#[derive(Clone, Debug, PartialEq)]
pub enum AgeCurve {
    /// `(age, value)`, linear between points and constant outside.
    Points(Vec<(f64, f64)>),
    /// `exp(rate (1 − (reference / age)^power))`.
    Exponential {
        /// Not negative.
        rate: f64,
        /// Age where it is 1.
        reference: f64,
        /// Positive.
        power: f64,
    },
    /// `value · (t^power / (delay + t^power))^exponent`, with the time `t` since `start`.
    Growth {
        /// After a long time.
        value: f64,
        /// Age where it starts.
        start: f64,
        /// Positive.
        delay: f64,
        /// Positive.
        power: f64,
        /// Positive.
        exponent: f64,
    },
}

/// Term `factor / (age_shift + age^age_power) · (t^power / (delay + t^power))^exponent` of a
/// creep coefficient, with the age at loading and the time `t` under load.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CreepTerm {
    /// Not negative.
    pub factor: f64,
    /// Not negative.
    pub age_shift: f64,
    /// Not negative.
    pub age_power: f64,
    /// Positive.
    pub delay: f64,
    /// Positive.
    pub power: f64,
    /// Positive.
    pub exponent: f64,
}

/// Creep coefficient, relative to the elastic strain with the modulus of the law.
#[derive(Clone, Debug, PartialEq)]
pub enum CreepCoefficient {
    /// Sum of terms.
    Terms(Vec<CreepTerm>),
    /// Values by age at loading, one row each, and by time under load, from 0.
    Table {
        /// Increasing.
        ages: Vec<f64>,
        /// Increasing from 0.
        durations: Vec<f64>,
        /// A row per age.
        values: Vec<Vec<f64>>,
    },
}

/// Creep, shrinkage, and modulus of some members and shells.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgeingMaterial {
    /// Identifier.
    pub id: String,
    /// Members and shells.
    pub parts: Vec<u32>,
    /// Modulus over the one of the law; `None` is constant.
    pub modulus: Option<AgeCurve>,
    /// `None` does not creep.
    pub creep: Option<CreepCoefficient>,
    /// Strain without stress, negative when it shortens; `None` does not shrink.
    pub shrinkage: Option<AgeCurve>,
    /// Ageing coefficient χ: solves each interval in one step with the age-adjusted modulus.
    pub ageing_coefficient: Option<f64>,
}

/// Where a tendon goes.
#[derive(Clone, Debug, PartialEq)]
pub enum TendonLine {
    /// Members in a row on one line; offsets are from their axis, in their local y and z.
    Members(Vec<u32>),
    /// Over shells from a point to another at the same level, with z up and y to the left.
    Shells {
        /// Those that it crosses, at least.
        shells: Vec<u32>,
        /// Where it starts.
        from: [f64; 3],
        /// Where it ends.
        to: [f64; 3],
    },
}

/// Shape of a [`TendonPiece`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TendonShape {
    /// Straight.
    Line,
    /// Parabola with this `[y, z]` offset at half its length.
    Parabola([f64; 2]),
    /// Two parabolas without slope at both ends that join at this share of the length.
    Smooth(f64),
}

/// Part of the path of a tendon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TendonPiece {
    /// Distance along the line where it ends.
    pub to: f64,
    /// `[y, z]` offset there.
    pub offset: [f64; 2],
    /// Shape until there.
    pub shape: TendonShape,
}

/// How a tendon gets its force.
#[derive(Clone, Debug, PartialEq)]
pub enum Stressing {
    /// The same everywhere.
    Force(f64),
    /// The same everywhere, before it passes to the structure in its stage.
    Pretensioned(f64),
    /// By jacks, with friction and the slip of the anchorages.
    Jacks {
        /// `(from the start, force, slip)` of one or both ends, in the order they pull.
        pulls: Vec<(bool, f64, f64)>,
        /// Friction per angle turned, 1/rad.
        friction: f64,
        /// Friction by deviations, 1/length.
        wobble: f64,
    },
}

/// Loss of a steel at constant strain, by its initial stress over a reference one.
#[derive(Clone, Debug, PartialEq)]
pub enum RelaxationLaw {
    /// Share lost, a row per ratio and a value per time from 0.
    Table {
        /// Increasing.
        ratios: Vec<f64>,
        /// Increasing from 0.
        times: Vec<f64>,
        /// A row per ratio.
        values: Vec<Vec<f64>>,
    },
    /// `factor · exp(rate r) · (t / time)^(power (1 − r))` with the ratio `r`.
    Power {
        /// Not negative.
        factor: f64,
        /// Growth with the ratio.
        rate: f64,
        /// Time of the test.
        time: f64,
        /// Positive.
        power: f64,
    },
    /// `log10(1 + t / time) / divisor · (r − threshold)`.
    Logarithmic {
        /// Positive.
        time: f64,
        /// Positive.
        divisor: f64,
        /// Ratio without relaxation.
        threshold: f64,
    },
}

/// Prestressing tendon.
#[derive(Clone, Debug, PartialEq)]
pub struct StagedTendon {
    /// Identifier.
    pub id: String,
    /// Where it goes.
    pub line: TendonLine,
    /// `[y, z]` offset at its start.
    pub start: [f64; 2],
    /// Its path, until the end of the line.
    pub pieces: Vec<TendonPiece>,
    /// Area of the steel.
    pub area: f64,
    /// Its modulus.
    pub modulus: f64,
    /// Its force.
    pub stressing: Stressing,
    /// Whether it strains with the concrete around it.
    pub bonded: bool,
    /// Reference stress and law; `None` does not relax.
    pub relaxation: Option<(f64, RelaxationLaw)>,
    /// Chords of each piece; `None` is 8.
    pub chords: Option<usize>,
}

/// State of a stage by its factors, with loads that act then and go.
#[derive(Clone, Debug, PartialEq)]
pub struct StageCombination {
    /// Identifier, for [`Results::combination`].
    pub id: String,
    /// The stage.
    pub stage: String,
    /// What multiplies everything except the prestress.
    pub factor: f64,
    /// What multiplies the effect of the tendons.
    pub prestress_factor: f64,
    /// Cases and factors.
    pub loads: Vec<(String, f64)>,
    /// Whether members include the force of the tendons that balances itself in each section.
    pub primary: bool,
}

/// Columns whose shortening is compared.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShorteningOptions {
    /// Until this stage.
    pub stage: String,
    /// The column that the others are compared with.
    pub reference: String,
    /// Identifier and nodes from the lowest up, as many in each one.
    pub columns: Vec<(String, Vec<u32>)>,
}

fn set(value: &mut Value, key: &str, given: Option<Value>) {
    if let Some(given) = given {
        value[key] = given;
    }
}

fn curve(curve: &AgeCurve) -> Value {
    match curve {
        AgeCurve::Points(points) => json!({ "points": points }),
        AgeCurve::Exponential {
            rate,
            reference,
            power,
        } => json!({"exponential": {"rate": rate, "reference": reference, "power": power}}),
        AgeCurve::Growth {
            value,
            start,
            delay,
            power,
            exponent,
        } => json!({"growth": {"final": value, "start": start, "delay": delay,
            "power": power, "exponent": exponent}}),
    }
}

fn material(m: &AgeingMaterial) -> Value {
    let mut value = json!({"id": m.id, "parts": m.parts});
    set(&mut value, "modulus", m.modulus.as_ref().map(curve));
    set(&mut value, "shrinkage", m.shrinkage.as_ref().map(curve));
    let coefficient = m.ageing_coefficient.map(|c| json!(c));
    set(&mut value, "ageing_coefficient", coefficient);
    let creep = m.creep.as_ref().map(|creep| match creep {
        CreepCoefficient::Terms(terms) => {
            let term = |t: &CreepTerm| {
                json!({"factor": t.factor, "age_shift": t.age_shift, "age_power": t.age_power,
                    "delay": t.delay, "power": t.power, "exponent": t.exponent})
            };
            json!({"terms": terms.iter().map(term).collect::<Vec<_>>()})
        }
        CreepCoefficient::Table {
            ages,
            durations,
            values,
        } => json!({"table": {"ages": ages, "durations": durations, "values": values}}),
    });
    set(&mut value, "creep", creep);
    value
}

impl Structure {
    /// The structure through its construction, with creep, shrinkage, and prestressing. Each
    /// stage is a case of the results with its id, the state accumulated until then, and
    /// [`Results::staged`] has the forces of the tendons and the shortening of columns.
    ///
    /// Every part of the structure appears in some stage, and its loads are cases that a stage
    /// applies. The combinations of the structure do not take part: those of the options start
    /// from the state of a stage, and [`Self::concrete_design`] uses their names and those of
    /// the stages. Needs [`Self::allow_experimental`].
    pub fn staged_construction(&self, options: &StagedOptions) -> Result<Results, AnalysisFault> {
        let one = |value: f64, quantity| si(self.units, [value], quantity)[0];
        let pair = |values: [f64; 2]| si(self.units, values, Dimension::LENGTH);
        let stages = options.stages.iter().map(|s| {
            let loads = s
                .loads
                .iter()
                .map(|l| json!({"case": l.case, "factor": l.factor, "only_new": l.only_new}));
            let settlements = s.settlements.iter().map(|(node, dof, value)| {
                let turn = matches!(dof, Dof::Rx | Dof::Ry | Dof::Rz);
                let value = if turn {
                    *value
                } else {
                    one(*value, Dimension::LENGTH)
                };
                json!({"node": node, "dof": format!("{dof:?}"), "value": value})
            });
            let mut value = json!({"id": s.id, "time": s.time, "add": s.add,
                "remove": s.remove, "add_supports": s.add_supports,
                "remove_supports": s.remove_supports, "loads": loads.collect::<Vec<_>>(),
                "settlements": settlements.collect::<Vec<_>>(), "tendons": s.tendons,
                "position": if s.deformed { "deformed" } else { "design" }});
            set(&mut value, "age", s.age.map(|v| json!(v)));
            value
        });
        let tendons = options.tendons.iter().map(|t| {
            let pieces = t.pieces.iter().map(|p| {
                let mut value = json!({"to": one(p.to, Dimension::LENGTH),
                    "offset": pair(p.offset)});
                match p.shape {
                    TendonShape::Line => {}
                    TendonShape::Parabola(middle) => value["middle"] = json!(pair(middle)),
                    TendonShape::Smooth(joint) => value["joint"] = json!(joint),
                }
                value
            });
            let mut value = json!({"id": t.id, "start": pair(t.start),
                "pieces": pieces.collect::<Vec<_>>(), "area": one(t.area, Dimension::AREA),
                "modulus": one(t.modulus, Dimension::STRESS), "bonded": t.bonded});
            match &t.line {
                TendonLine::Members(members) => value["members"] = json!(members),
                TendonLine::Shells { shells, from, to } => {
                    value["shells"] = json!(shells);
                    value["from_point"] = json!(si(self.units, *from, Dimension::LENGTH));
                    value["to_point"] = json!(si(self.units, *to, Dimension::LENGTH));
                }
            }
            match &t.stressing {
                Stressing::Force(force) => value["force"] = json!(one(*force, Dimension::FORCE)),
                Stressing::Pretensioned(force) => {
                    value["force"] = json!(one(*force, Dimension::FORCE));
                    value["pretensioned"] = json!(true);
                }
                Stressing::Jacks {
                    pulls,
                    friction,
                    wobble,
                } => {
                    let pulls = pulls.iter().map(|(start, force, slip)| {
                        json!({"end": if *start { "start" } else { "finish" },
                            "force": one(*force, Dimension::FORCE),
                            "slip": one(*slip, Dimension::LENGTH)})
                    });
                    value["jacking"] = pulls.collect();
                    value["friction"] = json!(friction);
                    value["wobble"] = json!(wobble / one(1.0, Dimension::LENGTH));
                }
            }
            if let Some((reference, law)) = &t.relaxation {
                let mut loss = match law {
                    RelaxationLaw::Table {
                        ratios,
                        times,
                        values,
                    } => json!({"table": {"ratios": ratios, "times": times, "values": values}}),
                    RelaxationLaw::Power {
                        factor,
                        rate,
                        time,
                        power,
                    } => json!({"power": {"factor": factor, "rate": rate, "time": time,
                        "power": power}}),
                    RelaxationLaw::Logarithmic {
                        time,
                        divisor,
                        threshold,
                    } => json!({"logarithmic": {"time": time, "divisor": divisor,
                        "threshold": threshold}}),
                };
                loss["reference"] = json!(one(*reference, Dimension::STRESS));
                value["relaxation"] = loss;
            }
            set(&mut value, "chords", t.chords.map(|v| json!(v)));
            value
        });
        let combinations = options.combinations.iter().map(|c| {
            json!({"id": c.id, "stage": c.stage, "factor": c.factor,
                "prestress_factor": c.prestress_factor, "loads": super::terms_json(&c.loads),
                "primary": c.primary})
        });
        let mut body = json!({"stages": stages.collect::<Vec<_>>(),
            "materials": options.materials.iter().map(material).collect::<Vec<_>>(),
            "tendons": tendons.collect::<Vec<_>>(),
            "combinations": combinations.collect::<Vec<_>>(), "changes": options.changes,
            "second_order": options.second_order});
        set(&mut body, "steps", options.steps.map(|v| json!(v)));
        set(
            &mut body,
            "member_parts",
            options.member_parts.map(|v| json!(v)),
        );
        let shortening = options.shortening.as_ref().map(|s| {
            let columns = s.columns.iter();
            let columns = columns.map(|(id, nodes)| json!({"id": id, "nodes": nodes}));
            json!({"stage": s.stage, "reference": s.reference,
                "columns": columns.collect::<Vec<_>>()})
        });
        set(&mut body, "shortening", shortening);
        self.run(json!({"method": "stagedConstruction", "options": body}))
    }
}
