//! `sheetWalls`: embedded walls and the bottom of their excavation.
//!
//! Here are the input and its checks; [`crate::run`] solves it. The method needs no structure.
use crate::analysis_input::Analysis;
use crate::concrete_sections::{unique, within};
use crate::extensions::{nonempty, optional};
use crate::input::{Execution, Object};
use crate::retaining_walls::{check_not_negative, check_positive, invalid, missing};
use engine_core::EResult;
use engine_geo::earth_pressure::{Distribution, Lateral, Segment};
use engine_geo::sheet_wall::{
    self, free_length, skempton, ClayBottom, Drainage, SpringLayer, StagedWall, WallLayer,
};
use serde::Deserialize;

const STATIONS: usize = 20;
/// Of an endless excavation over its width, for a bearing factor that needs a finite length.
const LONG: f64 = 1e9;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Options {
    #[serde(default)]
    pub walls: Vec<Object<Wall>>,
    #[serde(default)]
    pub bottoms: Vec<Object<Bottom>>,
    #[serde(default)]
    pub piping: Vec<Object<Piping>>,
    #[serde(default)]
    pub anchors: Vec<Object<Anchor>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Wall {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    layers: Vec<Object<Layer>>,
    #[serde(default, deserialize_with = "optional")]
    water_unit_weight: Option<f64>,
    #[serde(default)]
    pub methods: Vec<String>,
    #[serde(default)]
    pub states: Vec<Object<State>>,
    #[serde(default, deserialize_with = "optional")]
    stations: Option<usize>,
    #[serde(default, deserialize_with = "optional")]
    pub staged: Option<Object<Staged>>,
}

/// Soil of both sides of the wall.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Layer {
    thickness: f64,
    unit_weight: f64,
    #[serde(default, deserialize_with = "optional")]
    saturated_unit_weight: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    friction_angle: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    cohesion: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    undrained_strength: Option<f64>,
    /// What it grows per metre below the top of the layer.
    #[serde(default, deserialize_with = "optional")]
    strength_gradient: Option<f64>,
    /// Instead of those of Rankine.
    #[serde(default, deserialize_with = "optional")]
    active: Option<Object<Law>>,
    #[serde(default, deserialize_with = "optional")]
    passive: Option<Object<Law>>,
    #[serde(default, deserialize_with = "optional")]
    at_rest: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    subgrade: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Law {
    coefficient: f64,
    #[serde(default)]
    constant: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Conditions {
    excavation: f64,
    #[serde(default)]
    surcharge: f64,
    #[serde(default)]
    excavation_surcharge: f64,
    #[serde(default, deserialize_with = "optional")]
    water_behind: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    water_front: Option<f64>,
    #[serde(default)]
    seepage: bool,
    #[serde(default)]
    pressures: Vec<Object<Pressure>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Pressure {
    top: f64,
    bottom: f64,
    pub at_top: f64,
    pub at_bottom: f64,
}

/// Pressures that the caller gives, linear between two depths.
pub(crate) fn given(pressures: &[Object<Pressure>]) -> EResult<Distribution> {
    let segment = |Object(p): &Object<Pressure>| Segment {
        top: p.top,
        bottom: p.bottom,
        at_top: p.at_top,
        at_bottom: p.at_bottom,
    };
    let segments = pressures.iter().map(segment).collect();
    Distribution::new(segments).map_err(within("pressures".into()))
}

/// Excavation for limit equilibrium.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct State {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    conditions: Object<Conditions>,
    /// Without a default: 1 leaves the wall about to fail.
    passive_factor: f64,
    #[serde(default, deserialize_with = "optional")]
    support_depth: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Staged {
    length: f64,
    stiffness: f64,
    mesh: f64,
    #[serde(default, deserialize_with = "optional")]
    initial_water: Option<f64>,
    pub stages: Vec<Object<Stage>>,
    #[serde(default)]
    pub soil_pressures: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Stage {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    conditions: Object<Conditions>,
    #[serde(default)]
    pub place: Vec<Object<Support>>,
    #[serde(default)]
    pub remove: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Support {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    depth: f64,
    stiffness: f64,
    #[serde(default)]
    preload: f64,
    #[serde(default, deserialize_with = "optional")]
    pub strength: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Bottom {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    excavation: f64,
    width: f64,
    #[serde(default, deserialize_with = "optional")]
    length: Option<f64>,
    unit_weight: f64,
    #[serde(default)]
    surcharge: f64,
    strength: f64,
    #[serde(default)]
    pub side_strength: f64,
    #[serde(default, deserialize_with = "optional")]
    pub firm_depth: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Piping {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    head: f64,
    embedment: f64,
    saturated_unit_weight: f64,
    water_unit_weight: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Anchor {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    depth: f64,
    wedge_depth: f64,
    friction_angle: f64,
    #[serde(default)]
    inclination: f64,
}

impl Law {
    fn build(&self) -> Lateral {
        Lateral {
            coefficient: self.coefficient,
            cohesion: self.constant,
            cohesion_gradient: 0.0,
        }
    }
}

impl Layer {
    fn build(&self, wet: bool, passive_factor: f64) -> EResult<WallLayer> {
        check_positive(&[
            ("thickness", self.thickness),
            ("unit_weight", self.unit_weight),
            (
                "saturated_unit_weight",
                self.saturated_unit_weight.unwrap_or(1.0),
            ),
        ])?;
        if wet && self.saturated_unit_weight.is_none() {
            return Err(missing(
                "`saturated_unit_weight` is missing, and there is water.",
            ));
        }
        for (name, law) in [("active", &self.active), ("passive", &self.passive)] {
            if let Some(Object(law)) = law {
                check_not_negative(&[(name, law.coefficient)])?;
            }
        }
        let (angle, cohesion, drainage) = match (self.friction_angle, self.undrained_strength) {
            (Some(_), Some(_)) => {
                return Err(invalid(
                    "`friction_angle` and `undrained_strength` exclude each other.",
                ))
            }
            (None, Some(_)) if self.cohesion.is_some() => {
                return Err(invalid("`cohesion` goes with `friction_angle`."))
            }
            (None, Some(strength)) => (Some(0.0), strength, Drainage::Undrained),
            (angle, None) => (angle, self.cohesion.unwrap_or(0.0), Drainage::Drained),
        };
        let gradient = self.gradient()?;
        let law = |given: &Option<Object<Law>>, rankine: fn(f64, f64) -> EResult<Lateral>| match (
            given, angle,
        ) {
            (Some(Object(law)), _) => Ok(law.build()),
            (None, Some(angle)) => rankine(angle, cohesion),
            (None, None) => Err(missing(
                "it needs `friction_angle`, `undrained_strength`, or `active` and `passive`.",
            )),
        };
        let passive = law(&self.passive, Lateral::rankine_passive)?.with_gradient(2.0 * gradient);
        Ok(WallLayer {
            thickness: self.thickness,
            unit_weight: self.unit_weight,
            saturated_unit_weight: self.saturated_unit_weight.unwrap_or(self.unit_weight),
            active: law(&self.active, Lateral::rankine_active)?.with_gradient(-2.0 * gradient),
            passive: Lateral {
                coefficient: passive_factor * passive.coefficient,
                cohesion: passive_factor * passive.cohesion,
                cohesion_gradient: passive_factor * passive.cohesion_gradient,
            },
            drainage,
        })
    }
}

impl Layer {
    /// What the undrained strength grows per metre, Pa/m.
    fn gradient(&self) -> EResult<f64> {
        let Some(gradient) = self.strength_gradient else {
            return Ok(0.0);
        };
        let Some(strength) = self.undrained_strength else {
            return Err(invalid("`strength_gradient` is for `undrained_strength`."));
        };
        if self.active.is_some() || self.passive.is_some() {
            return Err(invalid(
                "`strength_gradient` changes the pressures of Rankine: with `active` or `passive`, divide the layer and give the `constant` of each part.",
            ));
        }
        if strength + gradient * self.thickness < 0.0 {
            return Err(invalid(
                "with this `strength_gradient` the strength is negative at the bottom of the layer.",
            ));
        }
        Ok(gradient)
    }
}

impl Conditions {
    fn wet(&self) -> bool {
        self.water_behind.is_some() || self.water_front.is_some()
    }

    fn build(&self, wall: &Wall) -> EResult<sheet_wall::Conditions> {
        let extra = if self.pressures.is_empty() {
            None
        } else {
            Some(given(&self.pressures)?)
        };
        let dry = sheet_wall::Conditions::dry(self.excavation);
        Ok(sheet_wall::Conditions {
            surcharge: self.surcharge,
            excavation_surcharge: self.excavation_surcharge,
            water_behind: self.water_behind,
            water_front: self.water_front,
            water_unit_weight: wall.water_unit_weight.unwrap_or(dry.water_unit_weight),
            seepage: self.seepage,
            extra,
            ..dry
        })
    }
}

/// A state ready to solve.
pub(crate) struct Limit {
    pub layers: Vec<WallLayer>,
    pub conditions: sheet_wall::Conditions,
    pub support: Option<f64>,
}

impl Wall {
    pub fn stations(&self) -> usize {
        self.stations.unwrap_or(STATIONS)
    }

    fn layers(&self, wet: bool, passive_factor: f64) -> EResult<Vec<WallLayer>> {
        let build = |(i, Object(layer)): (usize, &Object<Layer>)| {
            let place = within(format!("layer {}", i + 1));
            layer.build(wet, passive_factor).map_err(place)
        };
        self.layers.iter().enumerate().map(build).collect()
    }

    pub fn limit(&self, state: &State) -> EResult<Limit> {
        let Object(conditions) = &state.conditions;
        Ok(Limit {
            layers: self.layers(conditions.wet(), state.passive_factor)?,
            conditions: conditions.build(self)?,
            support: state.support_depth,
        })
    }

    /// The elastic wall and its stages.
    pub fn staged(&self, staged: &Staged) -> EResult<(StagedWall, Vec<sheet_wall::Stage>)> {
        let wet =
            staged.initial_water.is_some() || staged.stages.iter().any(|s| s.0.conditions.0.wet());
        let mut layers = Vec::with_capacity(self.layers.len());
        for (i, (soil, Object(layer))) in self
            .layers(wet, 1.0)?
            .into_iter()
            .zip(&self.layers)
            .enumerate()
        {
            let need = |value: Option<f64>, name: &str| {
                value.ok_or_else(|| {
                    missing(format!("layer {}: `staged` needs its `{name}`.", i + 1))
                })
            };
            layers.push(SpringLayer {
                soil,
                at_rest: need(layer.at_rest, "at_rest")?,
                subgrade: need(layer.subgrade, "subgrade")?,
            });
        }
        let mut placed: Vec<&str> = Vec::new();
        let mut stages = Vec::with_capacity(staged.stages.len());
        for Object(stage) in &staged.stages {
            let place = within(format!("stage {}", stage.id));
            let find = |id: &String| {
                placed.iter().position(|p| p == id).ok_or_else(|| {
                    missing(format!(
                        "no previous stage places support {id} to remove it."
                    ))
                })
            };
            let remove = stage.remove.iter().map(find).collect::<EResult<_>>();
            let support = |Object(s): &Object<Support>| sheet_wall::Support {
                depth: s.depth,
                stiffness: s.stiffness,
                preload: s.preload,
                strength: s.strength.unwrap_or(f64::INFINITY),
            };
            stages.push(sheet_wall::Stage {
                remove: remove.map_err(&place)?,
                conditions: stage.conditions.0.build(self).map_err(&place)?,
                place: stage.place.iter().map(support).collect(),
            });
            placed.extend(stage.place.iter().map(|s| s.0.id.as_str()));
        }
        let wall = StagedWall {
            layers,
            length: staged.length,
            stiffness: staged.stiffness,
            initial_water: staged.initial_water,
            mesh: staged.mesh,
        };
        Ok((wall, stages))
    }

    fn rows(&self) -> usize {
        let limit = (self.states.len())
            .saturating_mul(self.methods.len())
            .saturating_mul(self.stations().saturating_add(1));
        // The mesh has 2000 pieces at most, and at least one between changes of the ground.
        let staged = self.staged.as_ref().map_or(0, |Object(s)| {
            let pieces = (s.length / s.mesh).ceil().clamp(1.0, 2000.0) as usize;
            let soil = if s.soil_pressures { 4 * pieces } else { 0 };
            (pieces + 1 + soil).saturating_mul(s.stages.len())
        });
        limit.saturating_add(staged)
    }

    fn check(&self) -> EResult<()> {
        if self.layers.is_empty() {
            return Err(invalid("`layers` cannot be empty."));
        }
        if self.methods.is_empty() != self.states.is_empty() {
            return Err(invalid("`methods` and `states` go together."));
        }
        if self.methods.is_empty() && self.staged.is_none() {
            return Err(invalid(
                "it needs `methods` with `states`, `staged`, or both.",
            ));
        }
        if !(1..=1000).contains(&self.stations()) {
            return Err(invalid("`stations` must be from 1 to 1000."));
        }
        let staged = self.staged.iter().flat_map(|s| &s.0.stages);
        let conditions = (self.states.iter().map(|s| &s.0.conditions.0))
            .chain(staged.map(|s| &s.0.conditions.0));
        let wet = conditions.into_iter().any(Conditions::wet)
            || (self.staged.as_ref()).is_some_and(|s| s.0.initial_water.is_some());
        match self.water_unit_weight {
            None if wet => {
                return Err(missing(
                    "there is water and `water_unit_weight` is missing.",
                ))
            }
            Some(weight) => check_positive(&[("water_unit_weight", weight)])?,
            None => {}
        }
        unique("method", self.methods.iter())?;
        unique("state", self.states.iter().map(|s| &s.0.id))?;
        for name in &self.methods {
            if !["cantilever", "cantilever_blum", "free_earth", "fixed_earth"]
                .contains(&name.as_str())
            {
                return Err(invalid(format!(
                    "method {name} is not cantilever, cantilever_blum, free_earth, or fixed_earth."
                )));
            }
        }
        let anchored =
            (self.methods.iter()).find(|m| ["free_earth", "fixed_earth"].contains(&m.as_str()));
        for Object(state) in &self.states {
            let place = within(format!("state {}", state.id));
            check_positive(&[("passive_factor", state.passive_factor)]).map_err(&place)?;
            let limit = self.limit(state).map_err(&place)?;
            limit.conditions.check(&limit.layers).map_err(&place)?;
            match (anchored, state.support_depth) {
                (Some(method), None) => {
                    return Err(place(missing(format!("{method} needs `support_depth`."))))
                }
                (_, Some(depth)) if !(0.0..limit.conditions.excavation).contains(&depth) => {
                    return Err(place(invalid(
                        "`support_depth` must be between 0 and the bottom of the excavation.",
                    )))
                }
                _ => {}
            }
        }
        if let Some(Object(staged)) = &self.staged {
            let place = within("staged".into());
            if staged.stages.is_empty() {
                return Err(place(invalid("`stages` cannot be empty.")));
            }
            unique("stage", staged.stages.iter().map(|s| &s.0.id)).map_err(&place)?;
            let supports = staged.stages.iter().flat_map(|s| &s.0.place);
            unique("support", supports.map(|s| &s.0.id)).map_err(&place)?;
            let (wall, stages) = self.staged(staged).map_err(&place)?;
            wall.check(&stages).map_err(&place)?;
        }
        Ok(())
    }
}

impl Bottom {
    pub fn build(&self) -> ClayBottom {
        ClayBottom {
            excavation: self.excavation,
            width: self.width,
            unit_weight: self.unit_weight,
            surcharge: self.surcharge,
            strength: self.strength,
        }
    }

    /// Of Skempton.
    pub fn bearing_factor(&self) -> EResult<f64> {
        let length = self.length.unwrap_or(LONG * self.width);
        let (long, wide) = (length.max(self.width), length.min(self.width));
        check_positive(&[("length", length)])?;
        skempton(self.excavation, wide, long)
    }
}

impl Piping {
    pub fn build(&self) -> sheet_wall::Piping {
        sheet_wall::Piping {
            head: self.head,
            embedment: self.embedment,
            saturated_unit_weight: self.saturated_unit_weight,
            water_unit_weight: self.water_unit_weight,
        }
    }
}

impl Anchor {
    pub fn free_length(&self) -> EResult<f64> {
        free_length(
            self.depth,
            self.wedge_depth,
            self.inclination,
            self.friction_angle,
        )
    }
}

impl Options {
    /// Rows that the results will have, for the limit on their memory.
    pub fn rows(&self) -> usize {
        let walls = self.walls.iter().map(|w| w.0.rows());
        walls.fold(0, usize::saturating_add)
    }

    fn check(&self) -> EResult<()> {
        if self.walls.is_empty()
            && self.bottoms.is_empty()
            && self.piping.is_empty()
            && self.anchors.is_empty()
        {
            return Err(invalid(
                "it needs `walls`, `bottoms`, `piping`, or `anchors`.",
            ));
        }
        unique("wall", self.walls.iter().map(|w| &w.0.id))?;
        unique("bottom", self.bottoms.iter().map(|b| &b.0.id))?;
        unique("piping", self.piping.iter().map(|p| &p.0.id))?;
        unique("anchor", self.anchors.iter().map(|a| &a.0.id))?;
        for Object(wall) in &self.walls {
            wall.check().map_err(within(format!("wall {}", wall.id)))?;
        }
        for Object(bottom) in &self.bottoms {
            let factor = bottom.bearing_factor();
            let factor = factor.and_then(|nc| bottom.build().bjerrum_eide(nc));
            let block = (bottom.build()).terzaghi(bottom.side_strength, bottom.firm_depth, 1.0);
            factor
                .and(block.map(|_| ()))
                .map_err(within(format!("bottom {}", bottom.id)))?;
        }
        for Object(piping) in &self.piping {
            let factor = piping.build().exit_factor();
            factor.map_err(within(format!("piping {}", piping.id)))?;
        }
        for Object(anchor) in &self.anchors {
            let length = anchor.free_length();
            length.map_err(within(format!("anchor {}", anchor.id)))?;
        }
        Ok(())
    }
}

pub(crate) fn validate(e: &Execution) -> EResult<()> {
    let Some(Analysis::SheetWalls {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Ok(());
    };
    e.without_structure("sheetWalls")?;
    options.check().map_err(within("sheetWalls".into()))
}
