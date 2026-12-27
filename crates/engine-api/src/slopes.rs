//! `slopes`: stability of slopes by limit equilibrium, and their displacement in an earthquake.
//!
//! Here are the input and its checks; [`crate::run`] solves it. The method needs no structure.
use crate::analysis_input::Analysis;
use crate::concrete_sections::{unique, within};
use crate::extensions::{nonempty, optional};
use crate::input::{Execution, Object};
use crate::retaining_walls::{check_not_negative, check_positive, invalid, missing};
use engine_core::EResult;
use engine_geo::earth_pressure;
use engine_geo::slope::{
    self, seepage_pressure, Action, Bond, CircleSearch, Consolidated, DepthFrom, Ground, Method,
    Point, PorePressure, Region, SideForce, SlipSurface, Strength, Undrained, WaterPressure,
};
use serde::Deserialize;

const SLICES: usize = 40;
const DIVISIONS: usize = 12;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Options {
    #[serde(default)]
    soils: Vec<Object<Soil>>,
    #[serde(default)]
    pub slopes: Vec<Object<Slope>>,
    #[serde(default)]
    pub infinite_slopes: Vec<Object<InfiniteSlope>>,
    #[serde(default)]
    pub records: Vec<Object<Record>>,
    /// m/s², for the records.
    #[serde(default, deserialize_with = "optional")]
    gravity: Option<f64>,
}

/// Accelerations of the ground at equal steps.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Record {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub step: f64,
    pub accelerations: Vec<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Soil {
    #[serde(deserialize_with = "nonempty")]
    id: String,
    unit_weight: f64,
    #[serde(default, deserialize_with = "optional")]
    saturated_unit_weight: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    cohesion: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    friction_angle: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    undrained_strength: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    strength_gradient: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    strength_from: Option<String>,
    #[serde(default, deserialize_with = "optional")]
    strength_level: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pore_pressure_ratio: Option<f64>,
    #[serde(default)]
    dry: bool,
    /// Of a soil that does not drain in the states with `consolidated_in`.
    #[serde(default, deserialize_with = "optional")]
    consolidated_undrained: Option<Object<Envelope>>,
}

/// Line of the total stresses of undrained tests on consolidated samples.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    cohesion: f64,
    friction_angle: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Slope {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    regions: Vec<Object<Area>>,
    pub states: Vec<Object<State>>,
    methods: Vec<String>,
    /// Of `morgenstern_price`.
    #[serde(default, deserialize_with = "optional")]
    side_force: Option<Vec<[f64; 2]>>,
    #[serde(default)]
    anchors: Vec<Object<Anchor>>,
    #[serde(default)]
    pub surfaces: Vec<Object<Surface>>,
    #[serde(default, deserialize_with = "optional")]
    pub search: Option<Object<Search>>,
    #[serde(default, deserialize_with = "optional")]
    slices: Option<usize>,
    #[serde(default)]
    pub critical_acceleration: bool,
    /// Writes those of every slice.
    #[serde(default)]
    pub forces: bool,
    /// Writes that of every anchor.
    #[serde(default)]
    pub anchor_forces: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Area {
    soil: String,
    outline: Vec<Point>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Anchor {
    #[serde(deserialize_with = "nonempty")]
    id: String,
    head: Point,
    end: Point,
    force: f64,
    action: String,
    #[serde(default, deserialize_with = "optional")]
    bond: Option<Object<Grout>>,
    #[serde(default, deserialize_with = "optional")]
    head_strength: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Grout {
    length: f64,
    resistance: f64,
}

/// What acts on the slope besides its weight.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct State {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    #[serde(default, deserialize_with = "optional")]
    water: Option<Object<Water>>,
    #[serde(default)]
    surcharges: Vec<Object<Surcharge>>,
    #[serde(default, deserialize_with = "optional")]
    crack: Option<Object<Crack>>,
    #[serde(default, deserialize_with = "optional")]
    seismic: Option<Object<Seismic>>,
    /// Soils that are others in this state.
    #[serde(default)]
    replacements: Vec<Object<Replacement>>,
    /// State whose water the ground had when it consolidated.
    #[serde(default, deserialize_with = "optional")]
    consolidated_in: Option<String>,
    #[serde(default, deserialize_with = "optional")]
    pub required_factor: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Replacement {
    soil: String,
    by: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Water {
    line: Vec<Point>,
    unit_weight: f64,
    #[serde(default, deserialize_with = "optional")]
    pressure: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Surcharge {
    from: f64,
    to: f64,
    pressure: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Crack {
    depth: f64,
    #[serde(default)]
    water_height: f64,
    #[serde(default, deserialize_with = "optional")]
    water_unit_weight: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Seismic {
    horizontal: f64,
    #[serde(default)]
    vertical: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Surface {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    #[serde(default, deserialize_with = "optional")]
    center: Option<Point>,
    #[serde(default, deserialize_with = "optional")]
    radius: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    points: Option<Vec<Point>>,
    #[serde(default, deserialize_with = "optional")]
    axis: Option<Point>,
    #[serde(default)]
    pub refine: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Search {
    toe: [f64; 2],
    crest: [f64; 2],
    #[serde(default)]
    pub minimum_depth: f64,
    #[serde(default, deserialize_with = "optional")]
    divisions: Option<usize>,
    #[serde(default, deserialize_with = "optional")]
    pub refine_vertices: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct InfiniteSlope {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    inclination: f64,
    depth: f64,
    unit_weight: f64,
    friction_angle: f64,
    #[serde(default)]
    cohesion: f64,
    #[serde(default, deserialize_with = "optional")]
    pore_pressure: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    seepage: Option<Object<Seepage>>,
    #[serde(default, deserialize_with = "optional")]
    seismic: Option<Object<Seismic>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Seepage {
    height: f64,
    unit_weight: f64,
    #[serde(default)]
    flow: f64,
}

impl Record {
    pub fn check(&self) -> EResult<()> {
        check_positive(&[("step", self.step)])?;
        if self.accelerations.len() < 2 {
            return Err(invalid("`accelerations` needs two values or more."));
        }
        Ok(())
    }
}

impl Seismic {
    fn build(&self) -> earth_pressure::Seismic {
        earth_pressure::Seismic {
            horizontal: self.horizontal,
            vertical: self.vertical,
        }
    }

    fn check(&self) -> EResult<()> {
        check_not_negative(&[("seismic.horizontal", self.horizontal)])?;
        if self.vertical >= 1.0 {
            return Err(invalid("`seismic.vertical` must be below 1."));
        }
        Ok(())
    }
}

impl Soil {
    /// `wet` is a state with water, if there is one.
    fn build(&self, wet: Option<&str>) -> EResult<slope::Soil> {
        let strength = match (self.friction_angle, self.undrained_strength) {
            (Some(friction_angle), None) => {
                if self.strength_gradient.is_some() {
                    return Err(invalid("`strength_gradient` is for `undrained_strength`."));
                }
                Strength::MohrCoulomb {
                    cohesion: self.cohesion.unwrap_or(0.0),
                    friction_angle,
                }
            }
            (None, Some(strength)) => {
                if self.cohesion.is_some() {
                    return Err(invalid(
                        "`cohesion` goes with `friction_angle`; here the strength is `undrained_strength`.",
                    ));
                }
                Strength::Undrained {
                    strength,
                    gradient: self.strength_gradient.unwrap_or(0.0),
                    from: self.origin()?,
                }
            }
            _ => {
                return Err(invalid(
                    "it needs `friction_angle` or `undrained_strength`, and not both.",
                ))
            }
        };
        if let (None, Some(state)) = (self.saturated_unit_weight, wet) {
            return Err(missing(format!(
                "`saturated_unit_weight` is missing, and state {state} has water."
            )));
        }
        let pore_pressure = match (self.pore_pressure_ratio, self.dry) {
            (Some(_), true) => {
                return Err(invalid(
                    "`dry` and `pore_pressure_ratio` exclude each other.",
                ))
            }
            (Some(ratio), false) => PorePressure::Ratio(ratio),
            (None, true) => PorePressure::None,
            (None, false) => PorePressure::Water,
        };
        Ok(slope::Soil {
            unit_weight: self.unit_weight,
            saturated_unit_weight: self.saturated_unit_weight.unwrap_or(self.unit_weight),
            strength,
            pore_pressure,
        })
    }

    fn origin(&self) -> EResult<DepthFrom> {
        let from = self.strength_from.as_deref();
        if self.strength_level.is_some() && from != Some("level") {
            return Err(invalid("`strength_level` needs `strength_from` level."));
        }
        match from {
            None if self.strength_gradient.is_some() => {
                Err(missing("`strength_gradient` needs `strength_from`."))
            }
            None | Some("surface") => Ok(DepthFrom::Surface),
            Some("region_top") => Ok(DepthFrom::RegionTop),
            Some("level") => self
                .strength_level
                .map(DepthFrom::Level)
                .ok_or_else(|| missing("`strength_from` level needs `strength_level`.")),
            Some(other) => Err(invalid(format!(
                "`strength_from` {other} is not surface, region_top, or level."
            ))),
        }
    }
}

impl Surface {
    pub fn build(&self) -> EResult<SlipSurface> {
        match (self.center, self.radius, &self.points) {
            (Some(center), Some(radius), None) => {
                if self.axis.is_some() {
                    return Err(invalid("a circle turns about its center; remove `axis`."));
                }
                SlipSurface::circle(center, radius)
            }
            (None, None, Some(points)) => {
                let polyline = SlipSurface::polyline(points.clone())?;
                match self.axis {
                    Some(axis) => polyline.with_axis(axis),
                    None => Ok(polyline),
                }
            }
            _ => Err(invalid(
                "it needs `center` and `radius`, or `points`, and not both.",
            )),
        }
    }
}

impl Search {
    pub fn build(&self, slices: usize) -> CircleSearch {
        CircleSearch {
            toe: self.toe,
            crest: self.crest,
            minimum_depth: self.minimum_depth,
            divisions: self.divisions.unwrap_or(DIVISIONS),
            slices,
        }
    }
}

impl Water {
    fn build(&self) -> EResult<slope::Water> {
        let pressure = match self.pressure.as_deref() {
            None | Some("piezometric") => WaterPressure::Piezometric,
            Some("parallel_flow") => WaterPressure::ParallelFlow,
            Some(other) => {
                return Err(invalid(format!(
                    "`water.pressure` {other} is not piezometric or parallel_flow."
                )))
            }
        };
        Ok(slope::Water {
            line: self.line.clone(),
            unit_weight: self.unit_weight,
            pressure,
        })
    }
}

impl State {
    /// ID of the soil that takes the place of another one in this state.
    fn soil<'a>(&'a self, id: &'a str) -> &'a str {
        let own = self.replacements.iter().find(|r| r.0.soil == id);
        own.map_or(id, |r| &r.0.by)
    }

    /// The slope with what acts on it in this state.
    fn load(
        &self,
        ground: Ground,
        consolidated: Option<Consolidated>,
        anchors: &[slope::Anchor],
    ) -> EResult<slope::Slope> {
        let water = self.water.as_ref().map(|w| w.0.build());
        let crack = self.crack.as_ref().map(|Object(crack)| {
            if crack.water_height > 0.0 && crack.water_unit_weight.is_none() {
                return Err(missing("`crack.water_height` needs `water_unit_weight`."));
            }
            Ok(slope::Crack {
                depth: crack.depth,
                water: crack.water_height,
                water_unit_weight: crack.water_unit_weight.unwrap_or(0.0),
            })
        });
        if let Some(Object(seismic)) = &self.seismic {
            seismic.check()?;
        }
        let surcharge = |Object(s): &Object<Surcharge>| slope::Surcharge {
            from: s.from,
            to: s.to,
            pressure: s.pressure,
        };
        Ok(slope::Slope {
            ground,
            water: water.transpose()?,
            surcharges: self.surcharges.iter().map(surcharge).collect(),
            anchors: anchors.to_vec(),
            crack: crack.transpose()?,
            seismic: self.seismic.as_ref().map(|s| s.0.build()),
            consolidated,
        })
    }
}

impl Slope {
    pub fn anchor(&self, index: usize) -> &str {
        &self.anchors[index].0.id
    }

    pub fn slices(&self) -> usize {
        self.slices.unwrap_or(SLICES)
    }

    pub fn method_names(&self) -> impl Iterator<Item = &str> {
        self.methods.iter().map(String::as_str)
    }

    /// Methods with their names, in the order given.
    pub fn methods(&self) -> EResult<Vec<(&str, Method)>> {
        let build = |name: &String| {
            let method = match name.as_str() {
                "fellenius" => Method::Fellenius,
                "bishop" => Method::Bishop,
                "janbu" => Method::Janbu,
                "spencer" => Method::Spencer,
                "morgenstern_price" => Method::MorgensternPrice(
                    self.side_force
                        .clone()
                        .map_or(SideForce::HalfSine, SideForce::Points),
                ),
                other => {
                    return Err(invalid(format!(
                        "method {other} is not fellenius, bishop, janbu, spencer, or morgenstern_price."
                    )))
                }
            };
            Ok(method)
        };
        let named = |name| Ok((String::as_str(name), build(name)?));
        self.methods.iter().map(named).collect()
    }

    /// The slope in each state, in their order.
    pub fn build(&self, options: &Options) -> EResult<Vec<slope::Slope>> {
        let wet = self.states.iter().find(|s| s.0.water.is_some());
        let wet = wet.map(|s| s.0.id.as_str());
        // The soils of the regions in a state, or as they are without one.
        let soils = |state: Option<&State>| {
            let soil = |(i, Object(area)): (usize, &Object<Area>)| {
                let id = state.map_or(area.soil.as_str(), |s| s.soil(&area.soil));
                let soil = options.soils.iter().find(|s| s.0.id == id);
                soil.map(|s| &s.0)
                    .ok_or_else(|| missing(format!("region {i}: soil {id} is missing.")))
            };
            let all = self.regions.iter().enumerate().map(soil);
            all.collect::<EResult<Vec<&Soil>>>()
        };
        let fill = |soils: &[&Soil]| {
            let region = |(Object(area), soil): (&Object<Area>, &&Soil)| {
                Ok(Region {
                    outline: area.outline.clone(),
                    soil: soil
                        .build(wet)
                        .map_err(within(format!("soil {}", soil.id)))?,
                })
            };
            let regions = self.regions.iter().zip(soils).map(region);
            Ground::new(regions.collect::<EResult<_>>()?)
        };
        let ground = fill(&soils(None)?)?;
        let anchors = self.anchors.iter().map(|Object(anchor)| {
            let action = match anchor.action.as_str() {
                "active" => Action::Active,
                "passive" => Action::Passive,
                other => {
                    return Err(invalid(format!(
                        "anchor {}: `action` {other} is not active or passive.",
                        anchor.id
                    )))
                }
            };
            Ok(slope::Anchor {
                head: anchor.head,
                end: anchor.end,
                force: anchor.force,
                bond: anchor.bond.as_ref().map(|Object(bond)| Bond {
                    length: bond.length,
                    resistance: bond.resistance,
                }),
                head_strength: anchor.head_strength,
                action,
            })
        });
        let anchors = anchors.collect::<EResult<Vec<_>>>()?;
        let states = self.states.iter().map(|Object(state)| {
            let place = within(format!("state {}", state.id));
            let load = || {
                let own = soils(Some(state))?;
                let ground = if state.replacements.is_empty() {
                    ground.clone()
                } else {
                    fill(&own)?
                };
                state.load(ground, self.consolidated(state, &own)?, &anchors)
            };
            load().map_err(place)
        });
        states.collect()
    }

    /// What the ground consolidated under before a state, whose soils are those of the regions.
    fn consolidated(&self, state: &State, soils: &[&Soil]) -> EResult<Option<Consolidated>> {
        let Some(id) = &state.consolidated_in else {
            return Ok(None);
        };
        let before = self.states.iter().find(|s| s.0.id == *id);
        let Object(before) = before
            .filter(|s| s.0.id != state.id)
            .ok_or_else(|| missing(format!("`consolidated_in`: {id} is not another state.")))?;
        let undrained = soils.iter().map(|soil| {
            let own = soil.consolidated_undrained.as_ref();
            own.map(|Object(own)| Undrained {
                cohesion: own.cohesion,
                friction_angle: own.friction_angle,
            })
        });
        let undrained: Vec<_> = undrained.collect();
        if undrained.iter().all(Option::is_none) {
            return Err(missing(
                "`consolidated_in` needs `consolidated_undrained` in a soil that does not drain.",
            ));
        }
        let water = before.water.as_ref().map(|w| w.0.build()).transpose()?;
        Ok(Some(Consolidated { water, undrained }))
    }

    /// Solutions that the results will have.
    fn solutions(&self) -> usize {
        let refined = self.surfaces.iter().filter(|s| s.0.refine).count();
        let search = self.search.as_ref();
        let searched = search.map_or(0, |s| 1 + usize::from(s.0.refine_vertices.is_some()));
        (self.surfaces.len() + refined + searched)
            .saturating_mul(self.states.len())
            .saturating_mul(self.methods.len())
    }

    fn check(&self, options: &Options) -> EResult<()> {
        if self.states.is_empty() || self.methods.is_empty() || self.regions.is_empty() {
            return Err(invalid(
                "`regions`, `states`, and `methods` cannot be empty.",
            ));
        }
        if self.surfaces.is_empty() && self.search.is_none() {
            return Err(invalid("it needs `surfaces`, `search`, or both."));
        }
        unique("state", self.states.iter().map(|s| &s.0.id))?;
        for Object(state) in &self.states {
            let check = || {
                check_positive(&[("required_factor", state.required_factor.unwrap_or(1.0))])?;
                unique(
                    "replaced soil",
                    state.replacements.iter().map(|r| &r.0.soil),
                )?;
                for Object(Replacement { soil, .. }) in &state.replacements {
                    if !self.regions.iter().any(|a| a.0.soil == *soil) {
                        return Err(invalid(format!(
                            "`replacements`: no region has the soil {soil}."
                        )));
                    }
                }
                Ok(())
            };
            check().map_err(within(format!("state {}", state.id)))?;
        }
        unique("anchor", self.anchors.iter().map(|a| &a.0.id))?;
        if self.anchor_forces && self.anchors.is_empty() {
            return Err(invalid("`anchor_forces` needs `anchors`."));
        }
        unique("surface", self.surfaces.iter().map(|s| &s.0.id))?;
        unique("method", self.methods.iter())?;
        if self.side_force.is_some() && !self.methods.iter().any(|m| m == "morgenstern_price") {
            return Err(invalid("`side_force` is for the method morgenstern_price."));
        }
        let methods = self.methods()?;
        for (_, method) in &methods {
            if let Method::MorgensternPrice(sides) = method {
                sides.check()?;
            }
        }
        let axial = |m: &Method| matches!(m, Method::Fellenius | Method::Bishop);
        let slices = self.slices();
        if !(1..=2000).contains(&slices) {
            return Err(invalid("`slices` must be from 1 to 2000."));
        }
        let refines = self.surfaces.iter().any(|s| s.0.refine)
            || (self.search.as_ref()).is_some_and(|s| s.0.refine_vertices.is_some());
        if refines && methods.iter().all(|(_, m)| axial(m)) {
            return Err(invalid(
                "a surface is refined with janbu, spencer, or morgenstern_price; add one of them.",
            ));
        }
        let built = self.build(options)?;
        for (Object(state), model) in self.states.iter().zip(&built) {
            let place = within(format!("state {}", state.id));
            if let Some(Object(search)) = &self.search {
                let place = within(format!("state {}: search", state.id));
                let vertices = search.refine_vertices.unwrap_or(3);
                if !(3..=100).contains(&vertices) {
                    return Err(place(invalid("`refine_vertices` must be from 3 to 100.")));
                }
                search.build(slices).check(&model.ground).map_err(&place)?;
                model.check().map_err(place)?;
            }
            for Object(surface) in &self.surfaces {
                let on = within(format!("surface {}", surface.id));
                if surface.points.is_some()
                    && surface.axis.is_none()
                    && methods.iter().any(|(_, m)| axial(m))
                {
                    return Err(on(missing(
                        "`points` need `axis` with fellenius and bishop, which only balance moments.",
                    )));
                }
                let cut = surface.build().and_then(|s| model.body(&s, slices));
                cut.map_err(on).map_err(&place)?;
            }
        }
        Ok(())
    }
}

impl InfiniteSlope {
    pub fn build(&self) -> EResult<slope::InfiniteSlope> {
        let pore_pressure = match (self.pore_pressure, &self.seepage) {
            (Some(_), Some(_)) => {
                return Err(invalid("`pore_pressure` and `seepage` exclude each other."))
            }
            (Some(pressure), None) => pressure,
            (None, Some(Object(s))) => {
                seepage_pressure(self.inclination, s.height, s.unit_weight, s.flow)?
            }
            (None, None) => 0.0,
        };
        if let Some(Object(seismic)) = &self.seismic {
            seismic.check()?;
        }
        Ok(slope::InfiniteSlope {
            inclination: self.inclination,
            depth: self.depth,
            unit_weight: self.unit_weight,
            cohesion: self.cohesion,
            friction_angle: self.friction_angle,
            pore_pressure,
            seismic: self.seismic.as_ref().map(|s| s.0.build()),
        })
    }
}

impl Options {
    /// Validation asked for it if there are records.
    pub fn gravity(&self) -> f64 {
        self.gravity.unwrap_or(0.0)
    }

    /// Rows that the results will have, for the limit on their memory.
    pub fn rows(&self) -> usize {
        let own = |slope: &Slope| {
            let slices = if slope.forces { slope.slices() } else { 0 };
            let anchors = if slope.anchor_forces {
                slope.anchors.len()
            } else {
                0
            };
            let slices = slices.saturating_add(anchors);
            let each = 1 + slices.saturating_add(self.records.len());
            slope.solutions().saturating_mul(each)
        };
        let slopes = self.slopes.iter().map(|s| own(&s.0));
        slopes.fold(self.infinite_slopes.len(), usize::saturating_add)
    }

    fn check(&self) -> EResult<()> {
        if self.slopes.is_empty() && self.infinite_slopes.is_empty() {
            return Err(invalid("it needs `slopes`, `infinite_slopes`, or both."));
        }
        unique("soil", self.soils.iter().map(|s| &s.0.id))?;
        unique("slope", self.slopes.iter().map(|s| &s.0.id))?;
        unique(
            "infinite slope",
            self.infinite_slopes.iter().map(|s| &s.0.id),
        )?;
        unique("record", self.records.iter().map(|r| &r.0.id))?;
        for Object(record) in &self.records {
            record
                .check()
                .map_err(within(format!("record {}", record.id)))?;
        }
        if !self.records.is_empty() {
            let gravity = self.gravity;
            let gravity = gravity.ok_or_else(|| missing("`records` need `gravity`, m/s²."))?;
            check_positive(&[("gravity", gravity)])?;
            if self.infinite_slopes.is_empty()
                && !self.slopes.iter().any(|s| s.0.critical_acceleration)
            {
                return Err(invalid(
                    "`records` need `critical_acceleration` in one of `slopes`.",
                ));
            }
        }
        for Object(slope) in &self.slopes {
            slope
                .check(self)
                .map_err(within(format!("slope {}", slope.id)))?;
        }
        for Object(slope) in &self.infinite_slopes {
            let factor = slope.build().and_then(|s| s.factor());
            factor.map_err(within(format!("infinite slope {}", slope.id)))?;
        }
        Ok(())
    }
}

pub(crate) fn validate(e: &Execution) -> EResult<()> {
    let Some(Analysis::Slopes {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Ok(());
    };
    e.without_structure("slopes")?;
    options.check().map_err(within("slopes".into()))
}
