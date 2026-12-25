//! Walls that bend, arch, or overturn out of their plane.
use super::{check, check_factor, invalid, not_negative, Options};
use crate::concrete_sections::{unique, within};
use crate::extensions::{nonempty, optional};
use crate::input::Object;
use engine_core::EResult;
use engine_design::masonry::arching::{self, Arching};
use engine_design::masonry::mechanism::{self, Blocks, CurvePoint, Load, Mechanism, Start};
use engine_design::masonry::slender::{Strip, StripState};
use engine_design::masonry::yield_line::{self, PanelStrength};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PressureDemand {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub pressure: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Arch {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    masonry: String,
    span: f64,
    thickness: f64,
    centroid: f64,
    #[serde(default, deserialize_with = "optional")]
    contact: Option<f64>,
    /// Takes the depth that resists most, an upper bound.
    #[serde(default)]
    best_contact: bool,
    gap: f64,
    #[serde(default, deserialize_with = "optional")]
    support_stiffness: Option<f64>,
    pub factor: f64,
    #[serde(default)]
    pub demands: Vec<Object<PressureDemand>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Panel {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    length: f64,
    height: f64,
    /// Moments per length, N·m/m.
    horizontal: f64,
    vertical: f64,
    sides: Object<Sides>,
    pub factor: f64,
    #[serde(default)]
    pub demands: Vec<Object<PressureDemand>>,
}

/// Moment of each side that holds the panel, 0 if it only rests there.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sides {
    #[serde(default, deserialize_with = "optional")]
    left: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    right: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    bottom: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    top: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SlenderWall {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    masonry: String,
    height: f64,
    thickness: f64,
    /// At the bottom and at the top, m.
    eccentricities: [f64; 2],
    pub factor: f64,
    pub demands: Vec<Object<SlenderDemand>>,
}

/// Per unit length of wall.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SlenderDemand {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub compression: f64,
    /// Toward the side of positive eccentricities; negative toward the other.
    #[serde(default)]
    pub pressure: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Facade {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    courses: Vec<Object<Course>>,
    #[serde(default)]
    loads: Vec<Object<FacadeLoad>>,
    /// From the face to the hinges, m.
    inset: f64,
    pub mechanisms: Vec<Object<FacadeMechanism>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Course {
    between: [f64; 2],
    faces: [f64; 2],
    weight: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FacadeLoad {
    at: [f64; 2],
    /// Down, N.
    #[serde(default)]
    weight: f64,
    /// Part of the weight that the earthquake also pushes, N; all of it unless given.
    #[serde(default, deserialize_with = "optional")]
    inertia: Option<f64>,
    /// Outward, N; negative for a tie.
    #[serde(default)]
    push: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FacadeMechanism {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// `overturning` or `bending`.
    kind: String,
    /// Of the hinge, m: the foot, or the weakest one, unless given.
    #[serde(default, deserialize_with = "optional")]
    height: Option<f64>,
    /// Share of the weights to compare with the multiplier.
    #[serde(default, deserialize_with = "optional")]
    pub demand: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    curve: Option<Object<Curve>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Curve {
    follow: [f64; 2],
    points: usize,
}

/// Slender wall with one demand.
pub(crate) struct Slender {
    /// Without equilibrium, `None`.
    pub state: Option<StripState>,
    /// With the compression of the demand, Pa, without the factor; `None` if it falls alone.
    pub pressure: Option<f64>,
}

pub(crate) struct Moving {
    pub height: f64,
    pub start: Start,
    pub curve: Vec<CurvePoint>,
}

fn check_demands(demands: &[Object<PressureDemand>]) -> EResult<()> {
    unique("demand", demands.iter().map(|d| &d.0.id))?;
    for Object(demand) in demands {
        let pressure = [("pressure", Some(demand.pressure))];
        check(&pressure, not_negative, "cannot be negative")
            .map_err(within(format!("demand {}", demand.id)))?;
    }
    Ok(())
}

impl Arch {
    pub fn solve(&self, options: &Options) -> EResult<Arching> {
        check_factor(self.factor)?;
        check_demands(&self.demands)?;
        if self.contact.is_some() == self.best_contact {
            return Err(invalid(
                "it needs one of `contact`, the depth of the contacts, and `best_contact`, which is an upper bound.",
            ));
        }
        let masonry = options.material(&self.masonry)?;
        arching::Arch {
            span: self.span,
            thickness: self.thickness,
            modulus: masonry.need("modulus", masonry.modulus)?,
            stress: masonry.need("crushing", masonry.crushing)?,
            centroid: self.centroid,
            contact: self.contact,
            gap: self.gap,
            support: self.support_stiffness,
        }
        .strength()
    }
}

impl Panel {
    pub fn solve(&self) -> EResult<PanelStrength> {
        check_factor(self.factor)?;
        check_demands(&self.demands)?;
        let Object(sides) = &self.sides;
        yield_line::Panel {
            length: self.length,
            height: self.height,
            horizontal: self.horizontal,
            vertical: self.vertical,
            sides: yield_line::Sides {
                left: sides.left,
                right: sides.right,
                bottom: sides.bottom,
                top: sides.top,
            },
        }
        .strength()
    }
}

impl SlenderWall {
    /// The strip and the stress that it resists.
    fn strip(&self, options: &Options) -> EResult<(Strip, f64)> {
        let masonry = options.material(&self.masonry)?;
        let strip = Strip {
            height: self.height,
            thickness: self.thickness,
            modulus: masonry.need("modulus", masonry.modulus)?,
            eccentricities: self.eccentricities,
        };
        Ok((strip, masonry.need("crushing", masonry.crushing)?))
    }

    pub fn check(&self, options: &Options) -> EResult<()> {
        check_factor(self.factor)?;
        if self.demands.is_empty() {
            return Err(invalid("it needs at least one of `demands`."));
        }
        unique("demand", self.demands.iter().map(|d| &d.0.id))?;
        let (strip, _) = self.strip(options)?;
        for Object(demand) in &self.demands {
            let place = within(format!("demand {}", demand.id));
            strip
                .state(demand.compression, demand.pressure)
                .map_err(place)?;
        }
        Ok(())
    }

    /// Compression that it resists alone, N/m, without the factor.
    pub fn compression(&self, options: &Options) -> EResult<f64> {
        let (strip, stress) = self.strip(options)?;
        strip.compression_strength(stress)
    }

    pub fn solve(&self, options: &Options, demand: &SlenderDemand) -> EResult<Slender> {
        let (strip, stress) = self.strip(options)?;
        let strip = if demand.pressure < 0.0 {
            strip.mirrored()
        } else {
            strip
        };
        let mut state = strip.state(demand.compression, demand.pressure.abs())?;
        if let Some(state) = state.as_mut().filter(|_| demand.pressure < 0.0) {
            state.eccentricity = -state.eccentricity;
        }
        let pressure = if demand.pressure == 0.0 {
            None
        } else {
            strip.pressure_strength(demand.compression, stress)?
        };
        Ok(Slender { state, pressure })
    }
}

impl Facade {
    pub fn rows(&self) -> usize {
        let curves = self.mechanisms.iter().map(|Object(m)| {
            let points = m.curve.as_ref().map_or(0, |c| c.0.points);
            points.saturating_add(1)
        });
        curves.fold(0, usize::saturating_add)
    }

    /// Start and curve of each mechanism.
    pub fn solve(&self) -> EResult<Vec<Moving>> {
        if self.mechanisms.is_empty() {
            return Err(invalid("it needs at least one of `mechanisms`."));
        }
        unique("mechanism", self.mechanisms.iter().map(|m| &m.0.id))?;
        let courses = self.courses.iter().map(|Object(course)| mechanism::Course {
            between: course.between,
            faces: course.faces,
            weight: course.weight,
        });
        let mut loads = Vec::with_capacity(self.loads.len());
        for (i, Object(load)) in self.loads.iter().enumerate() {
            let weights = [("weight", Some(load.weight)), ("inertia", load.inertia)];
            check(&weights, not_negative, "cannot be negative")
                .map_err(within(format!("loads[{i}]")))?;
            loads.push(Load {
                at: load.at,
                force: [load.push, -load.weight],
                inertia: load.inertia.unwrap_or(load.weight),
                upper: false,
            });
        }
        let facade = mechanism::Facade {
            courses: courses.collect(),
            loads,
            inset: self.inset,
        };
        let solve = |Object(asked): &Object<FacadeMechanism>| {
            asked
                .solve(&facade)
                .map_err(within(format!("mechanism {}", asked.id)))
        };
        self.mechanisms.iter().map(solve).collect()
    }
}

impl FacadeMechanism {
    fn solve(&self, facade: &mechanism::Facade) -> EResult<Moving> {
        check(
            &[("demand", self.demand)],
            not_negative,
            "cannot be negative",
        )?;
        let foot = facade.courses.first().map_or(0.0, |c| c.between[0]);
        let (height, blocks): (f64, Blocks) = match (self.kind.as_str(), self.height) {
            ("overturning", height) => {
                let height = height.unwrap_or(foot);
                (height, facade.overturning_at(height)?)
            }
            ("bending", Some(height)) => (height, facade.broken_at(height)?),
            ("bending", None) => facade.weakest()?,
            (other, _) => {
                return Err(invalid(format!(
                    "`kind` is overturning or bending, not {other}."
                )))
            }
        };
        let curve = match &self.curve {
            Some(Object(curve)) => {
                // Below the hinge nothing moves.
                let overturns = matches!(blocks.mechanism, Mechanism::Overturning { .. });
                if overturns && curve.follow[1] <= height {
                    return Err(invalid("`follow` is a point above the hinge."));
                }
                if curve.points > crate::MAX_JSON_ARRAY_ITEMS {
                    return Err(invalid(format!(
                        "a curve has at most {} points.",
                        crate::MAX_JSON_ARRAY_ITEMS
                    )));
                }
                blocks.curve(curve.follow, curve.points)?
            }
            None => vec![],
        };
        Ok(Moving {
            height,
            start: blocks.start()?,
            curve,
        })
    }
}
