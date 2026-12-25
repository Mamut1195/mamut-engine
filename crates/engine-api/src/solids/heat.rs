//! Heat of `solids`: materials with their hydration, and runs in time or steady.
use super::{Body, Curve, Directions, Face};
use crate::concrete_sections::{unique, within};
use crate::extensions::{nonempty, optional};
use crate::input::Object;
use crate::retaining_walls::{check_not_negative, check_positive, invalid, missing};
use engine_core::EResult;
use engine_elements_solid::heat::{HeatConditions, HeatFace, HeatMaterial, HeatRelease, Maturity};
use serde::Deserialize;

/// Steps of all the intervals of a run.
const MAX_STEPS: usize = 16_384;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Heat {
    materials: Vec<Object<Material>>,
    pub runs: Vec<Object<Run>>,
    /// Writes the gradient and flux at the integration points.
    #[serde(default)]
    pub points: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Material {
    #[serde(deserialize_with = "nonempty")]
    id: String,
    #[serde(default, deserialize_with = "optional")]
    conductivity: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    conductivities: Option<Vec<f64>>,
    #[serde(default, deserialize_with = "optional")]
    axis: Option<Vec<f64>>,
    #[serde(default, deserialize_with = "optional")]
    in_plane: Option<Vec<f64>>,
    capacity: f64,
    #[serde(default, deserialize_with = "optional")]
    release: Option<Object<Release>>,
}

/// Heat of hydration.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Release {
    /// Age and heat per volume given off until then.
    curve: Vec<[f64; 2]>,
    #[serde(default, deserialize_with = "optional")]
    activation: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    reference: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    kelvin_offset: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Run {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    #[serde(default, deserialize_with = "optional")]
    pub initial: Option<f64>,
    /// None for a steady run.
    #[serde(default)]
    pub intervals: Vec<Object<Interval>>,
    #[serde(default)]
    temperatures: Vec<Object<Given>>,
    #[serde(default)]
    exchanges: Vec<Object<Exchange>>,
    #[serde(default)]
    fluxes: Vec<Object<Flux>>,
    #[serde(default)]
    generation: Vec<Object<Generation>>,
}

/// Equal steps, with a result at the end.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Interval {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub step: f64,
    pub count: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Given {
    #[serde(deserialize_with = "nonempty")]
    place: String,
    #[serde(default, deserialize_with = "optional")]
    temperature: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    history: Option<Vec<[f64; 2]>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Exchange {
    #[serde(deserialize_with = "nonempty")]
    place: String,
    coefficient: f64,
    /// Of the air or the water.
    #[serde(default, deserialize_with = "optional")]
    temperature: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    history: Option<Vec<[f64; 2]>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Flux {
    #[serde(deserialize_with = "nonempty")]
    place: String,
    #[serde(default, deserialize_with = "optional")]
    flux: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    history: Option<Vec<[f64; 2]>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Generation {
    #[serde(deserialize_with = "nonempty")]
    material: String,
    #[serde(default, deserialize_with = "optional")]
    rate: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    history: Option<Vec<[f64; 2]>>,
}

/// Conditions of a run with their places found, for any time.
pub(crate) struct Conditions<'a> {
    temperatures: Vec<(&'a [usize], Curve)>,
    exchanges: Vec<(&'a [Face], f64, Curve)>,
    fluxes: Vec<(&'a [Face], Curve)>,
    /// Index of the material.
    generation: Vec<(usize, Curve)>,
    materials: usize,
}

impl Conditions<'_> {
    pub fn at(&self, time: f64) -> HeatConditions {
        let given = self.temperatures.iter().flat_map(|(nodes, curve)| {
            let value = curve.at(time);
            nodes.iter().map(move |&n| (n, value))
        });
        let exchanges = self
            .exchanges
            .iter()
            .flat_map(|(faces, coefficient, curve)| {
                let kind = HeatFace::Exchange {
                    coefficient: *coefficient,
                    outside: curve.at(time),
                };
                faces.iter().map(move |&(c, f)| (c, f, kind))
            });
        let fluxes = self.fluxes.iter().flat_map(|(faces, curve)| {
            let kind = HeatFace::Flux(curve.at(time));
            faces.iter().map(move |&(c, f)| (c, f, kind))
        });
        let mut generation = Vec::new();
        if !self.generation.is_empty() {
            generation = vec![0.0; self.materials];
            for (material, curve) in &self.generation {
                generation[*material] += curve.at(time);
            }
        }
        HeatConditions {
            temperatures: given.collect(),
            faces: exchanges.chain(fluxes).collect(),
            generation,
        }
    }
}

impl Release {
    fn build(&self) -> EResult<HeatRelease> {
        let maturity = match (self.activation, self.reference, self.kelvin_offset) {
            (None, None, None) => None,
            (Some(activation), Some(reference), Some(zero)) => Some(Maturity {
                activation,
                reference,
                zero,
            }),
            _ => {
                return Err(missing(
                    "`activation`, `reference`, and `kelvin_offset` go together: 273.15 is the offset of degrees Celsius.",
                ))
            }
        };
        let release = HeatRelease {
            curve: self.curve.iter().map(|p| (p[0], p[1])).collect(),
            maturity,
        };
        release.check()?;
        Ok(release)
    }
}

impl Heat {
    pub fn materials(&self, body: &Body) -> EResult<Vec<HeatMaterial>> {
        body.per_material(
            &self.materials,
            |m| &m.id,
            |m| {
                check_positive(&[("capacity", m.capacity)])?;
                let directions = Directions {
                    conductivity: m.conductivity,
                    conductivities: m.conductivities.as_ref(),
                    axis: m.axis.as_ref(),
                    in_plane: m.in_plane.as_ref(),
                };
                let release = m.release.as_ref().map(|r| r.0.build());
                Ok(HeatMaterial {
                    conductivity: directions.build(body.dim())?,
                    capacity: m.capacity,
                    release: release.transpose()?,
                })
            },
        )
    }

    /// Temperatures of the whole mesh that the results will have.
    pub fn states(&self) -> usize {
        let states = self.runs.iter().map(|r| r.0.intervals.len().max(1));
        states.fold(0, usize::saturating_add)
    }

    pub fn check(&self, body: &Body) -> EResult<()> {
        self.materials(body)?;
        if self.runs.is_empty() {
            return Err(invalid("`runs` cannot be empty."));
        }
        unique("run", self.runs.iter().map(|r| &r.0.id))?;
        for Object(run) in &self.runs {
            run.check(body).map_err(within(format!("run {}", run.id)))?;
        }
        Ok(())
    }
}

impl Run {
    fn check(&self, body: &Body) -> EResult<()> {
        let conditions = self.conditions(body)?;
        if self.intervals.is_empty() {
            let curves = conditions.temperatures.iter().map(|t| &t.1);
            let curves = curves.chain(conditions.exchanges.iter().map(|e| &e.2));
            let curves = curves.chain(conditions.fluxes.iter().map(|f| &f.1));
            let mut curves = curves.chain(conditions.generation.iter().map(|g| &g.1));
            if self.initial.is_some() || !curves.all(Curve::is_constant) {
                return Err(invalid(
                    "without `intervals` it is steady, and takes no `initial` or `history`.",
                ));
            }
            return Ok(());
        }
        if self.initial.is_none() {
            return Err(missing(
                "with `intervals` it needs `initial`, the temperature at time 0.",
            ));
        }
        unique("interval", self.intervals.iter().map(|i| &i.0.id))?;
        let mut steps = 0_usize;
        for Object(interval) in &self.intervals {
            let place = within(format!("interval {}", interval.id));
            check_positive(&[("step", interval.step)]).map_err(&place)?;
            if interval.count == 0 {
                return Err(place(invalid("`count` must be 1 or more.")));
            }
            steps = steps.saturating_add(interval.count);
        }
        if steps > MAX_STEPS {
            return Err(invalid(format!(
                "{steps} steps, and the most is {MAX_STEPS}: use longer ones."
            )));
        }
        Ok(())
    }

    pub fn conditions<'a>(&self, body: &'a Body) -> EResult<Conditions<'a>> {
        let at = |list: &str, place: &str| within(format!("{list} at {place}"));
        let temperatures = self.temperatures.iter().map(|Object(t)| {
            let curve = Curve::new("temperature", t.temperature, t.history.as_ref());
            Ok((
                body.nodes(&t.place)?,
                curve.map_err(at("temperatures", &t.place))?,
            ))
        });
        let exchanges = self.exchanges.iter().map(|Object(x)| {
            let place = at("exchanges", &x.place);
            check_not_negative(&[("coefficient", x.coefficient)]).map_err(&place)?;
            let curve = Curve::new("temperature", x.temperature, x.history.as_ref());
            Ok((body.faces(&x.place)?, x.coefficient, curve.map_err(place)?))
        });
        let fluxes = self.fluxes.iter().map(|Object(f)| {
            let curve = Curve::new("flux", f.flux, f.history.as_ref());
            Ok((
                body.faces(&f.place)?,
                curve.map_err(at("fluxes", &f.place))?,
            ))
        });
        let generation = self.generation.iter().map(|Object(g)| {
            let known = body.materials.iter().position(|m| *m == g.material);
            let known = known.ok_or_else(|| {
                missing(format!(
                    "generation: the mesh has no material {}.",
                    g.material
                ))
            })?;
            let curve = Curve::new("rate", g.rate, g.history.as_ref());
            Ok((known, curve.map_err(at("generation", &g.material))?))
        });
        Ok(Conditions {
            temperatures: temperatures.collect::<EResult<_>>()?,
            exchanges: exchanges.collect::<EResult<_>>()?,
            fluxes: fluxes.collect::<EResult<_>>()?,
            generation: generation.collect::<EResult<_>>()?,
            materials: body.materials.len(),
        })
    }
}
