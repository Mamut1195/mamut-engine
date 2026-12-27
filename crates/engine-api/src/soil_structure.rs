//! `soilStructure`: footings that shake on their ground, and the period and damping of the
//! structures on them, with [`engine_geo::soil_structure`]. [`crate::run`] only writes the results.
//!
//! Also here, `model.base_springs`, that puts the springs of a footing in the model.
use crate::analysis_input::Analysis;
use crate::concrete_sections::{unique, within};
use crate::extensions::{nonempty, optional, Spring};
use crate::input::{Component, Execution, Object};
use crate::retaining_walls::{check_not_negative, check_positive, invalid, missing};
use engine_core::{EResult, EngineError};
use engine_geo::base_springs::{Base, Dynamic, Stiffness};
use engine_geo::soil_structure::{Direction, Oscillator};
use serde::Deserialize;
use serde_json::{json, Value};
use std::f64::consts::TAU;

const DOFS: [Component; 6] = [
    Component::Ux,
    Component::Uy,
    Component::Uz,
    Component::Rx,
    Component::Ry,
    Component::Rz,
];

fn by_dof(k: &Stiffness) -> [f64; 6] {
    [k.x, k.y, k.z, k.rotation_x, k.rotation_y, k.rotation_z]
}

/// One of `model.base_springs`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BaseSprings {
    /// Of the first of its six springs; the others follow it.
    id: u32,
    nodes: Vec<u32>,
    width_x: f64,
    width_y: f64,
    #[serde(default)]
    depth: f64,
    shear_modulus: f64,
    poisson: f64,
    #[serde(default, deserialize_with = "optional")]
    rotation: Option<[[f64; 3]; 3]>,
    #[serde(default, deserialize_with = "optional")]
    density: Option<f64>,
    /// 1/s.
    #[serde(default, deserialize_with = "optional")]
    frequency: Option<f64>,
}

impl BaseSprings {
    /// Its six springs, along the sides of the footing.
    pub fn springs(&self) -> EResult<Vec<Spring>> {
        let find = || {
            let base = Base {
                width_x: self.width_x,
                width_y: self.width_y,
                depth: self.depth,
                shear_modulus: self.shear_modulus,
                poisson: self.poisson,
            };
            let k = match (self.density, self.frequency) {
                (None, None) => base.stiffness()?,
                (Some(density), Some(f)) => base.dynamic(density, TAU * f)?.stiffness,
                _ => return Err(invalid(
                    "`density` and `frequency` go together; without them the springs are static.",
                )),
            };
            if self.id > u32::MAX - 5 {
                return Err(invalid("its springs take six ids from `id` on; lower it."));
            }
            let one = |(i, (dof, k)): (u32, (Component, f64))| Spring {
                id: self.id + i,
                nodes: self.nodes.clone(),
                kind: "spring.linear".into(),
                dof,
                k: Some(k),
                law: None,
                direction: None,
                rotation: self.rotation,
            };
            Ok((0..)
                .zip(DOFS.into_iter().zip(by_dof(&k)))
                .map(one)
                .collect())
        };
        find().map_err(within(format!("base_springs {}", self.id)))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Options {
    foundations: Vec<Object<Foundation>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Foundation {
    #[serde(deserialize_with = "nonempty")]
    id: String,
    width_x: f64,
    width_y: f64,
    #[serde(default)]
    depth: f64,
    shear_modulus: f64,
    poisson: f64,
    density: f64,
    #[serde(default)]
    soil_damping: f64,
    /// 1/s.
    #[serde(default)]
    frequencies: Vec<f64>,
    #[serde(default)]
    structures: Vec<Object<OneMass>>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Along {
    X,
    Y,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OneMass {
    #[serde(deserialize_with = "nonempty")]
    id: String,
    direction: Along,
    mass: f64,
    height: f64,
    damping: f64,
    #[serde(default, deserialize_with = "optional")]
    period: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    stiffness: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    damping_exponent: Option<f64>,
}

impl Foundation {
    fn base(&self) -> Base {
        Base {
            width_x: self.width_x,
            width_y: self.width_y,
            depth: self.depth,
            shear_modulus: self.shear_modulus,
            poisson: self.poisson,
        }
    }

    /// Ground at a frequency, 1/s, with the damping of the material in its dashpots.
    fn at(&self, frequency: f64, ground: &Dynamic) -> Value {
        let r = &ground.radiation;
        let radiation = [r.x, r.y, r.z, r.rotation_x, r.rotation_y, r.rotation_z];
        let springs = DOFS.iter().zip(by_dof(&ground.stiffness)).zip(radiation);
        let springs: Vec<_> = springs
            .map(|((dof, k), radiation)| {
                json!({"dof": format!("{:?}", dof.dof()), "stiffness": k,
                    "radiation": radiation,
                    "dashpot": 2.0 * k * (radiation + self.soil_damping) / (TAU * frequency)})
            })
            .collect();
        json!({"frequency": frequency, "reduced_frequency": ground.reduced_frequency,
            "springs": springs})
    }

    fn solve(&self) -> EResult<Value> {
        if self.frequencies.is_empty() && self.structures.is_empty() {
            return Err(missing("it needs `frequencies` or `structures`."));
        }
        check_not_negative(&[("soil_damping", self.soil_damping)])?;
        unique("structure", self.structures.iter().map(|s| &s.0.id))?;
        let base = self.base();
        let mut impedances = Vec::with_capacity(self.frequencies.len());
        for &f in &self.frequencies {
            check_positive(&[("frequencies", f)])?;
            impedances.push(self.at(f, &base.dynamic(self.density, TAU * f)?));
        }
        let mut structures = Vec::with_capacity(self.structures.len());
        for Object(s) in &self.structures {
            let place = within(format!("structure {}", s.id));
            structures.push(s.solve(self).map_err(place)?);
        }
        Ok(json!({"id": self.id, "impedances": impedances, "structures": structures}))
    }
}

impl OneMass {
    fn solve(&self, on: &Foundation) -> EResult<Value> {
        let stiffness = match (self.period, self.stiffness) {
            (Some(period), None) => {
                check_positive(&[("period", period)])?;
                self.mass * (TAU / period) * (TAU / period)
            }
            (None, Some(k)) => k,
            _ => return Err(invalid("give `period` or `stiffness`, with a fixed base.")),
        };
        let own = Oscillator {
            mass: self.mass,
            stiffness,
            height: self.height,
            damping: self.damping,
            exponent: self.damping_exponent.unwrap_or(2.0),
        };
        let direction = match self.direction {
            Along::X => Direction::X,
            Along::Y => Direction::Y,
        };
        let found = own.on(&on.base(), on.density, on.soil_damping, direction)?;
        Ok(
            json!({"id": self.id, "period": found.period, "lengthening": found.lengthening,
            "damping": found.damping, "foundation_damping": found.foundation_damping,
            "ground": on.at(1.0 / found.period, &found.ground)}),
        )
    }
}

impl Options {
    /// Rows that the results will have at most, for the limit on their memory.
    pub fn rows(&self) -> usize {
        let each = |f: &Object<Foundation>| 6 * (f.0.frequencies.len() + f.0.structures.len());
        self.foundations
            .iter()
            .map(each)
            .fold(0, usize::saturating_add)
    }

    /// In the order given; `tick` runs before each one.
    pub fn solve<E: From<EngineError>>(
        &self,
        tick: &mut dyn FnMut() -> Result<(), E>,
    ) -> Result<Vec<Value>, E> {
        if self.foundations.is_empty() {
            return Err(missing("it needs `foundations`.").into());
        }
        unique("foundation", self.foundations.iter().map(|f| &f.0.id))?;
        let mut found = Vec::with_capacity(self.foundations.len());
        for Object(f) in &self.foundations {
            tick()?;
            let place = within(format!("foundation {}", f.id));
            found.push(f.solve().map_err(place)?);
        }
        Ok(found)
    }
}

pub(crate) fn validate(e: &Execution) -> EResult<()> {
    let Some(Analysis::SoilStructure {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Ok(());
    };
    e.without_structure("soilStructure")?;
    (options.solve::<EngineError>(&mut || Ok(())))
        .map(|_| ())
        .map_err(within("soilStructure".into()))
}
