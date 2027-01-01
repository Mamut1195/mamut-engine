//! `foundations`: rigid footings under supports of the structure, and their ground.
//!
//! Here are the input and its geometry; [`crate::run`] takes the reactions and compares them
//! with the ground. The concrete of a footing is apart, in [`crate::concrete_footings`].
mod ground;

use crate::concrete_line::{cross, dot, unit};
use crate::concrete_members::{loads, named};
use crate::concrete_sections::{unique, within};
use crate::extensions::{nonempty, optional};
use crate::input::{Execution, Object};
use engine_core::math;
use engine_core::{Dim, Dof, EResult, EngineError};
use engine_geo::bearing::{
    self, HansenGeneral, LowerSoil, Method, Meyerhof, Punching, Reduction, SeismicCoefficients,
    Stiffness, Terzaghi, TwoLayers, Vesic,
};
use engine_geo::footing::{self, Load, Plan, Point, StrapFooting, StrapLine, Straps};
use engine_geo::settlement::{Compressibility, Elastic, Preconsolidation, SoilLayer};
use engine_geo::{GeoResult, StressProfile, StressResult};
use serde::Deserialize;

const UP: [f64; 3] = [0.0, 0.0, 1.0];
/// Largest part of a unit vector that rounding leaves.
const STRAIGHT: f64 = 1e-9;
/// Largest difference of level between the nodes of a footing, or of place between a column of a
/// group of piles and its node, m.
pub(crate) const LEVEL: f64 = 1e-6;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Options {
    #[serde(default)]
    pub footings: Vec<Object<Footing>>,
    #[serde(default)]
    pub straps: Vec<Object<Strap>>,
    #[serde(default)]
    pub soils: Vec<Object<Soil>>,
    /// Factor of the weight of the footings in each case or combination; 1 for the others.
    #[serde(default)]
    pub weight_factors: Vec<Object<WeightFactor>>,
    #[serde(default, deserialize_with = "optional")]
    pub resistance_factors: Option<Object<ResistanceFactors>>,
    #[serde(default, deserialize_with = "optional")]
    pub settlement: Option<Object<Settlement>>,
    /// Groups of piles under supports.
    #[serde(default, deserialize_with = "optional")]
    pub piles: Option<Object<crate::piles::Options>>,
    #[serde(default)]
    pub base_springs: Vec<Object<ground::BaseSprings>>,
    #[serde(default)]
    pub pullouts: Vec<Object<ground::Pullout>>,
}

/// Rigid beam from the center of a footing to that of another, with no ground under it. It
/// takes the moment of the columns that are off center. A footing at a corner has two.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Strap {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub footings: [String; 2],
    /// On its stretch between the footings, N/m.
    #[serde(default)]
    pub weight: f64,
}

impl Strap {
    pub fn joins(&self, id: &str) -> bool {
        self.footings.iter().any(|f| f == id)
    }
}

/// Rectangular footing under one support or several. The nodes are at the top of the footing.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Footing {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub node: u32,
    /// The other supports of a combined footing.
    #[serde(default)]
    pub more_nodes: Vec<u32>,
    /// Sides along `along` and normal to it, m.
    pub size: [f64; 2],
    pub thickness: f64,
    #[serde(default = "first")]
    along: [f64; 3],
    /// Center of the footing from `node`, in the directions of its sides, m.
    #[serde(default)]
    pub offset: [f64; 2],
    /// Of the footing and what lies on it, N.
    #[serde(default)]
    pub weight: f64,
    /// Of the water under the base, Pa.
    #[serde(default)]
    pub water_pressure: f64,
    /// Horizontal force of the ground in front, N.
    #[serde(default)]
    pub passive: f64,
    /// Of the base below the ground surface, m.
    #[serde(default, deserialize_with = "optional")]
    pub depth: Option<f64>,
    /// Effective vertical stress of the ground at the base before building, Pa.
    #[serde(default, deserialize_with = "optional")]
    pub overburden: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pub soil: Option<String>,
    /// Cases and combinations compared with the ground.
    #[serde(default)]
    pub strength: Vec<String>,
    /// Slice of the footing of a long wall, across it: nothing happens at its ends.
    #[serde(default)]
    pub strip: bool,
    /// Of the whole footing that a `strip` is a slice of, for its settlement, m.
    #[serde(default, deserialize_with = "optional")]
    pub strip_length: Option<f64>,
    /// Asks for each case apart, not only for the worst.
    #[serde(default)]
    pub results_by_case: bool,
}

pub(crate) fn first() -> [f64; 3] {
    [1.0, 0.0, 0.0]
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Soil {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// Largest contact pressure that it takes, Pa.
    #[serde(default, deserialize_with = "optional")]
    pub pressure: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pub sliding: Option<Object<Sliding>>,
    #[serde(default, deserialize_with = "optional")]
    pub bearing: Option<Object<Bearing>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Sliding {
    /// Coefficient.
    pub friction: f64,
    /// Pa, over the area in contact.
    #[serde(default)]
    pub adhesion: f64,
}

/// Strength of the ground under the base; see [`engine_geo::bearing`].
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Bearing {
    pub methods: Vec<String>,
    pub cohesion: f64,
    /// Radians.
    pub friction_angle: f64,
    /// Effective, N/m³.
    pub unit_weight: f64,
    #[serde(default)]
    pub base_adhesion: f64,
    /// Two thirds of the strength, for ground that fails before it moves as a block.
    #[serde(default)]
    local_shear: bool,
    /// The same effect, from the stiffness of the ground.
    #[serde(default, deserialize_with = "optional")]
    rigidity: Option<Object<Rigidity>>,
    #[serde(default, deserialize_with = "optional")]
    seismic: Option<Object<Seismic>>,
    /// Another ground below.
    #[serde(default, deserialize_with = "optional")]
    lower: Option<Object<Lower>>,
}

/// Ground under the first one, with one way to share the load between both: `punching` or
/// `projected_area` for a weaker one, and `failure_depth` for a stronger one.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Lower {
    /// Of the ground between the base and this one, m.
    thickness: f64,
    cohesion: f64,
    /// Radians.
    friction_angle: f64,
    /// Effective, N/m³.
    unit_weight: f64,
    #[serde(default, deserialize_with = "optional")]
    punching: Option<Object<Sides>>,
    #[serde(default)]
    projected_area: bool,
    #[serde(default, deserialize_with = "optional")]
    failure_depth: Option<f64>,
}

/// Of the block that punches the first ground.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sides {
    coefficient: f64,
    adhesion: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rigidity {
    /// Pa.
    shear_modulus: f64,
    #[serde(default)]
    volumetric_strain: f64,
}

/// Inertia of the ground itself in some cases; that of the structure is in their forces.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Seismic {
    from: Vec<String>,
    horizontal: f64,
    /// Positive when it lightens the ground.
    #[serde(default)]
    vertical: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WeightFactor {
    from: String,
    factor: f64,
}

/// They multiply what the ground resists; each is 1 unless given.
#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct ResistanceFactors {
    pub overturning: f64,
    pub sliding: f64,
    pub uplift: f64,
    pub bearing: f64,
}

impl Default for ResistanceFactors {
    fn default() -> Self {
        Self {
            overturning: 1.0,
            sliding: 1.0,
            uplift: 1.0,
            bearing: 1.0,
        }
    }
}

/// The ground under all the footings, whose bases are at the same level.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Settlement {
    /// Cases and combinations of service.
    pub service: Vec<String>,
    /// Asks for what each footing settles for the load of each one.
    #[serde(default)]
    pub flexibility: bool,
    /// From the base down; under the last one nothing deforms.
    layers: Vec<Object<Layer>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Layer {
    thickness: f64,
    modulus: f64,
    poisson: f64,
    /// Effective, N/m³.
    unit_weight: f64,
    #[serde(default, deserialize_with = "optional")]
    consolidation: Option<Object<Consolidation>>,
}

/// Either `volume_compressibility` or the indices.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Consolidation {
    #[serde(default, deserialize_with = "optional")]
    volume_compressibility: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    indices: Option<Object<Indices>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Indices {
    compression: f64,
    recompression: f64,
    void_ratio: f64,
    /// Largest effective stress of the past, Pa, or its ratio to the present one.
    #[serde(default, deserialize_with = "optional")]
    preconsolidation: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    overconsolidation_ratio: Option<f64>,
}

/// Effective stress under a base, in the kPa of [`StressProfile`].
pub(crate) struct Profile<'a> {
    /// At the base, Pa.
    pub overburden: f64,
    pub layers: &'a [Object<Layer>],
}

impl StressProfile for Profile<'_> {
    fn total_depth_m(&self) -> f64 {
        let layers = self.layers.iter();
        layers.fold(0.0, |sum, l| sum + l.0.thickness)
    }

    fn stresses_at(&self, depth_m: f64) -> GeoResult<StressResult> {
        let (mut stress, mut left) = (self.overburden, depth_m);
        for Object(layer) in self.layers {
            let inside = left.min(layer.thickness);
            stress += inside * layer.unit_weight;
            left -= inside;
        }
        // Everything is effective here: the water is already out of the weights.
        Ok(StressResult {
            depth_m,
            total_vertical_kpa: stress / 1e3,
            pore_pressure_kpa: 0.0,
            effective_vertical_kpa: stress / 1e3,
            assumed_parameters: vec![],
            correlated_parameters: vec![],
            range_parameters: vec![],
        })
    }
}

/// Global coordinates of a node.
pub(crate) fn place(e: &Execution, id: u32) -> EResult<[f64; 3]> {
    let node = e.model.nodes.iter().find(|n| n.id.0 == id);
    let node = node.ok_or_else(|| missing(format!("node {id} is missing.")))?;
    Ok(node.coordinates)
}

/// Checks that a node has the vertical reaction that `what` takes.
pub(crate) fn held(e: &Execution, node: u32, what: &str) -> EResult<()> {
    let mut supports = e.model.supports.iter().filter(|s| s.node.0 == node);
    if supports.any(|s| s.restrained.contains(&Dof::Uz)) {
        return Ok(());
    }
    Err(invalid(format!(
        "node {node} needs a support in Uz: the {what} takes its reaction."
    )))
}

/// Horizontal direction `along`, the one normal to it, and up.
pub(crate) fn horizontal(along: [f64; 3]) -> EResult<[[f64; 3]; 3]> {
    let (along, size) = unit(along);
    if size == 0.0 || dot(along, UP).abs() > STRAIGHT {
        return Err(invalid("`along` needs a horizontal direction."));
    }
    Ok([along, cross(UP, along), UP])
}

fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

fn missing(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0003", message)
}

pub(crate) fn positive(value: f64) -> bool {
    value.is_finite() && value > 0.0
}

pub(crate) fn not_negative(value: f64) -> bool {
    value.is_finite() && value >= 0.0
}

impl Bearing {
    /// The methods for a footing whose longer side is `length`, m.
    pub fn methods(&self, length: f64) -> EResult<Vec<(&str, Box<dyn Method>)>> {
        let method = |name: &String| -> EResult<Box<dyn Method>> {
            Ok(match name.as_str() {
                "terzaghi" => Box::new(Terzaghi),
                "meyerhof" => Box::new(Meyerhof),
                "hansen" => Box::new(HansenGeneral {
                    full_length: length,
                }),
                "vesic" => Box::new(Vesic),
                _ => {
                    return Err(invalid(format!(
                        "bearing method {name} is not terzaghi, meyerhof, hansen, or vesic."
                    )))
                }
            })
        };
        let all = self.methods.iter();
        all.map(|name| Ok((name.as_str(), method(name)?))).collect()
    }

    /// Strength under a base with this effective stress, Pa.
    pub fn soil(&self, overburden: f64) -> EResult<bearing::Soil> {
        let soil = bearing::Soil {
            cohesion: self.cohesion,
            friction_angle: self.friction_angle,
            unit_weight: self.unit_weight,
            overburden,
            base_adhesion: self.base_adhesion,
        };
        if self.local_shear {
            soil.local_shear()
        } else {
            Ok(soil)
        }
    }

    /// Whether a method leaves without solution a footing that this force slides. With two
    /// layers no force slides it: [`Self::ultimate`] rejects every horizontal one.
    pub fn slid(&self, method: &dyn Method, horizontal: f64, resisted: f64) -> bool {
        horizontal > resisted
            && self.lower.is_none()
            && matches!(method.name(), "HansenGeneral" | "Vesic")
    }

    /// Ultimate pressure in a case or combination, Pa.
    pub fn ultimate(&self, method: &dyn Method, case: &bearing::Case, from: &str) -> EResult<f64> {
        let Some(Object(lower)) = &self.lower else {
            let reductions = self.reductions(from, case)?;
            return Ok(method.capacity(case)?.reduced(&reductions)?.ultimate);
        };
        let ground = TwoLayers {
            case: *case,
            thickness: lower.thickness,
            lower: LowerSoil {
                cohesion: lower.cohesion,
                friction_angle: lower.friction_angle,
                unit_weight: lower.unit_weight,
            },
        };
        let found = match (&lower.punching, lower.failure_depth) {
            (Some(Object(sides)), _) => ground.punching(
                method,
                &Punching {
                    coefficient: sides.coefficient,
                    adhesion: sides.adhesion,
                },
            ),
            (None, Some(depth)) => ground.weak_over_strong(method, depth),
            (None, None) => ground.projected_area(method),
        };
        Ok(found?.ultimate)
    }

    /// What lowers the capacity of a footing in a case or combination.
    fn reductions(&self, from: &str, case: &bearing::Case) -> EResult<Vec<Reduction>> {
        let mut all = Vec::new();
        if let Some(Object(rigidity)) = &self.rigidity {
            let stiffness = Stiffness {
                shear_modulus: rigidity.shear_modulus,
                volumetric_strain: rigidity.volumetric_strain,
            };
            all.push(stiffness.rigidity(case)?.reduction);
        }
        if let Some(Object(seismic)) = &self.seismic {
            if seismic.from.iter().any(|name| name == from) {
                all.push(seismic.reduction(&case.soil)?);
            }
        }
        Ok(all)
    }

    fn check(&self, known: Option<&[&str]>) -> EResult<()> {
        if self.methods(0.0)?.is_empty() {
            return Err(invalid("`bearing` needs at least one of its `methods`."));
        }
        unique("bearing method", self.methods.iter())?;
        if self.local_shear && self.rigidity.is_some() {
            return Err(invalid(
                "`local_shear` and `rigidity` count the same effect; give one of them.",
            ));
        }
        if let Some(Object(lower)) = &self.lower {
            let ways = [
                lower.punching.is_some(),
                lower.projected_area,
                lower.failure_depth.is_some(),
            ];
            if ways.into_iter().filter(|w| *w).count() != 1 {
                return Err(invalid(
                    "`lower` needs one of `punching`, `projected_area`, and `failure_depth`.",
                ));
            }
            if self.local_shear || self.rigidity.is_some() || self.seismic.is_some() {
                return Err(invalid(
                    "`lower` does not go with `local_shear`, `rigidity`, or `seismic`.",
                ));
            }
            let values = [
                lower.thickness,
                lower.cohesion,
                lower.friction_angle,
                lower.unit_weight,
            ];
            if !values.into_iter().all(not_negative)
                || lower.failure_depth.is_some_and(|d| !positive(d))
            {
                return Err(invalid(
                    "the values of `lower` cannot be negative, and `failure_depth` must be strictly positive.",
                ));
            }
        }
        let soil = self.soil(0.0)?;
        if let Some(Object(seismic)) = &self.seismic {
            if seismic.from.is_empty() {
                return Err(invalid("`seismic` needs `from`."));
            }
            named(known, &seismic.from).map_err(missing)?;
            if soil.cohesion > 0.0 {
                return Err(invalid("`seismic` needs ground without cohesion."));
            }
            seismic.reduction(&soil)?;
        }
        Ok(())
    }
}

impl Seismic {
    fn reduction(&self, soil: &bearing::Soil) -> EResult<Reduction> {
        let coefficients = SeismicCoefficients {
            horizontal: self.horizontal,
            vertical: self.vertical,
        };
        coefficients.soil_inertia(soil)
    }
}

impl Consolidation {
    pub(crate) fn build(&self) -> EResult<Compressibility> {
        let indices = match (self.volume_compressibility, &self.indices) {
            (Some(volume), None) => return Ok(Compressibility::Volume(volume)),
            (None, Some(Object(indices))) => indices,
            _ => {
                return Err(invalid(
                    "`consolidation` needs one of `volume_compressibility` and `indices`.",
                ))
            }
        };
        let past = match (indices.preconsolidation, indices.overconsolidation_ratio) {
            (Some(stress), None) => Preconsolidation::Stress(stress),
            (None, Some(ratio)) => Preconsolidation::Ratio(ratio),
            _ => {
                return Err(invalid(
                    "`indices` needs one of `preconsolidation` and `overconsolidation_ratio`.",
                ))
            }
        };
        Ok(Compressibility::Indices {
            compression: indices.compression,
            recompression: indices.recompression,
            void_ratio: indices.void_ratio,
            preconsolidation: past,
        })
    }
}

impl Settlement {
    pub fn layers(&self) -> EResult<Vec<SoilLayer>> {
        soil_layers(&self.layers)
    }

    pub fn profile(&self, overburden: f64) -> Profile<'_> {
        Profile {
            overburden,
            layers: &self.layers,
        }
    }
}

/// Checks the layers and gives them to the core.
pub(crate) fn soil_layers(layers: &[Object<Layer>]) -> EResult<Vec<SoilLayer>> {
    let layer = |Object(l): &Object<Layer>| {
        if !not_negative(l.unit_weight) {
            return Err(invalid("`unit_weight` of a layer cannot be negative."));
        }
        let consolidation = l.consolidation.as_ref();
        Ok(SoilLayer {
            thickness: l.thickness,
            elastic: Elastic {
                modulus: l.modulus,
                poisson: l.poisson,
            },
            compressibility: consolidation.map(|c| c.0.build()).transpose()?,
        })
    };
    layers.iter().map(layer).collect()
}

impl Footing {
    /// Global directions of its sides, and up.
    pub fn axes(&self) -> EResult<[[f64; 3]; 3]> {
        horizontal(self.along)
    }

    /// In its own axes, from the node.
    pub fn plan(&self) -> EResult<Plan> {
        Plan::rectangle(self.size[0], self.size[1], self.offset, 0.0)
    }

    /// Sides along global X and Y, for the settlement; `None` if they are not parallel to them.
    pub fn sides(&self) -> EResult<Option<[f64; 2]>> {
        let [along, ..] = self.axes()?;
        let [a, slice] = self.size;
        let b = self.strip_length.unwrap_or(slice);
        Ok(if along[1].abs() <= STRAIGHT {
            Some([a, b])
        } else if along[0].abs() <= STRAIGHT {
            Some([b, a])
        } else {
            None
        })
    }

    pub fn nodes(&self) -> impl Iterator<Item = u32> + '_ {
        std::iter::once(self.node).chain(self.more_nodes.iter().copied())
    }

    /// Global `[x, y]` of its center.
    pub fn center(&self, e: &Execution) -> EResult<[f64; 2]> {
        let node = place(e, self.node)?;
        let [first, second, _] = self.axes()?;
        Ok([0, 1].map(|k| node[k] + self.offset[0] * first[k] + self.offset[1] * second[k]))
    }

    /// Its nodes from the first one, in the directions of its sides.
    pub fn spots(&self, e: &Execution) -> EResult<Vec<Point>> {
        let first = place(e, self.node)?;
        let [along, across, _] = self.axes()?;
        let spot = |node| {
            let own = place(e, node)?;
            let arm = [0, 1, 2].map(|k| own[k] - first[k]);
            if arm[2].abs() > LEVEL {
                return Err(invalid(format!(
                    "node {node} is not at the level of node {}.",
                    self.node
                )));
            }
            Ok([dot(arm, along), dot(arm, across)])
        };
        self.nodes().map(spot).collect()
    }

    /// It seen by a strap, in global X and Y, with what its column gives at the level of the
    /// base, `half` the size of that column and a uniform load on it, Pa.
    pub fn strapped(
        &self,
        e: &Execution,
        load: Load,
        half: [f64; 2],
        weight: f64,
    ) -> EResult<StrapFooting> {
        let [along, ..] = self.axes()?;
        let angle = math::atan2(along[1], along[0]);
        Ok(StrapFooting {
            plan: Plan::rectangle(self.size[0], self.size[1], self.center(e)?, angle)?,
            column: footing::Column { load, half },
            weight,
        })
    }

    fn check(&self, e: &Execution, options: &Options, known: Option<&[&str]>) -> EResult<()> {
        self.plan()?;
        self.center(e)?;
        let loads = [self.weight, self.water_pressure, self.passive];
        let more = [self.depth, self.overburden].into_iter().flatten();
        if !positive(self.thickness) || !loads.into_iter().chain(more).all(not_negative) {
            return Err(invalid(
                "`thickness` must be positive, and `weight`, `water_pressure`, `passive`, `depth`, and `overburden` cannot be negative.",
            ));
        }
        for (i, node) in self.nodes().enumerate() {
            held(e, node, "footing")?;
            if self.nodes().take(i).any(|n| n == node) {
                return Err(invalid(format!("node {node} is there twice.")));
            }
        }
        if !self.more_nodes.is_empty() {
            for (node, spot) in self.nodes().zip(self.spots(e)?) {
                if (0..2).any(|k| (spot[k] - self.offset[k]).abs() > self.size[k] / 2.0) {
                    return Err(invalid(format!("node {node} is not over it.")));
                }
            }
        }
        if self.strip && !self.more_nodes.is_empty() {
            return Err(invalid(
                "a `strip` has one node, with the forces of the wall on its slice.",
            ));
        }
        if self.strip && self.offset[1] != 0.0 {
            return Err(invalid(
                "a `strip` is a slice of a longer footing: its second `offset` must be 0.",
            ));
        }
        if let Some(length) = self.strip_length {
            if !self.strip || !length.is_finite() || length < self.size[1] {
                return Err(invalid(
                    "`strip_length` is that of the whole footing of a `strip`: at least its slice.",
                ));
            }
        }
        named(known, &self.strength).map_err(missing)?;
        let Some(soil) = self.soil(options)? else {
            return Ok(());
        };
        if self.strength.is_empty() {
            return Err(invalid("`soil` needs `strength`."));
        }
        if soil.bearing.is_some() && (self.depth.is_none() || self.overburden.is_none()) {
            return Err(invalid(
                "the `bearing` of its soil needs `depth` and `overburden`.",
            ));
        }
        Ok(())
    }

    pub fn soil<'a>(&self, options: &'a Options) -> EResult<Option<&'a Soil>> {
        let Some(id) = &self.soil else {
            return Ok(None);
        };
        let soil = options.soils.iter().find(|s| s.0.id == *id);
        let soil = soil.ok_or_else(|| missing(format!("soil {id} is missing.")))?;
        Ok(Some(&soil.0))
    }
}

impl Soil {
    pub(crate) fn check(&self, known: Option<&[&str]>) -> EResult<()> {
        if self.pressure.is_some_and(|p| !positive(p)) {
            return Err(invalid("`pressure` must be strictly positive."));
        }
        if let Some(Object(sliding)) = &self.sliding {
            if ![sliding.friction, sliding.adhesion]
                .into_iter()
                .all(not_negative)
            {
                return Err(invalid("`friction` and `adhesion` cannot be negative."));
            }
        }
        if let Some(Object(bearing)) = &self.bearing {
            bearing.check(known)?;
        }
        Ok(())
    }
}

impl Options {
    pub fn footing(&self, id: &str) -> EResult<&Footing> {
        let found = self.footings.iter().find(|f| f.0.id == id);
        let found = found.ok_or_else(|| missing(format!("footing {id} is missing.")))?;
        Ok(&found.0)
    }

    pub fn weight_factor(&self, from: &str) -> f64 {
        let found = self.weight_factors.iter().find(|w| w.0.from == from);
        found.map_or(1.0, |w| w.0.factor)
    }

    pub fn factors(&self) -> ResistanceFactors {
        let given = self.resistance_factors.as_ref();
        given.map_or_else(ResistanceFactors::default, |f| f.0)
    }

    /// Rows of the cases that the footings give apart.
    pub fn rows(&self) -> usize {
        let service = self.settlement.as_ref().map_or(0, |s| s.0.service.len());
        let asked = self.footings.iter().filter(|f| f.0.results_by_case);
        asked.fold(0, |sum, f| sum.saturating_add(f.0.strength.len() + service))
    }

    fn check(&self, e: &Execution) -> EResult<()> {
        let known = loads(e)?;
        if self.footings.is_empty() && self.piles.is_none() {
            return Err(invalid("it needs at least one of `footings`, or `piles`."));
        }
        unique("footing", self.footings.iter().map(|f| &f.0.id))?;
        unique("soil", self.soils.iter().map(|s| &s.0.id))?;
        for Object(soil) in &self.soils {
            let place = within(format!("soil {}", soil.id));
            soil.check(known.as_deref()).map_err(place)?;
        }
        for (i, Object(footing)) in self.footings.iter().enumerate() {
            let place = within(format!("footing {}", footing.id));
            footing.check(e, self, known.as_deref()).map_err(&place)?;
            let mut before = self.footings[..i].iter();
            let shares =
                |f: &&Object<Footing>| f.0.nodes().any(|n| footing.nodes().any(|m| m == n));
            if let Some(other) = before.find(shares) {
                let text = format!("footing {} is under the same node.", other.0.id);
                return Err(place(invalid(text)));
            }
        }
        if let Some(Object(piles)) = &self.piles {
            piles
                .check_supports(e, self, known.as_deref())
                .map_err(within("piles".into()))?;
        }
        self.check_ground(e, known.as_deref())?;
        for Object(footing) in self.footings.iter().filter(|f| f.0.strip) {
            let springs = self.base_springs.iter().map(|s| &s.0.footing);
            let mut asked = springs.chain(self.pullouts.iter().map(|p| &p.0.footing));
            if asked.any(|id| *id == footing.id) {
                return Err(invalid(format!(
                    "footing {} is a `strip`, and its `base_springs` and `pullouts` depend on its whole length: give the whole footing for them.",
                    footing.id
                )));
            }
        }
        unique("strap", self.straps.iter().map(|s| &s.0.id))?;
        for Object(strap) in &self.straps {
            let place = within(format!("strap {}", strap.id));
            self.check_strap(e, strap).map_err(place)?;
        }
        for Object(footing) in &self.footings {
            let own: Vec<_> = self.straps_of(&footing.id).collect();
            if own.len() > 1 {
                let place = within(format!("footing {}", footing.id));
                self.check_joined(e, &own).map_err(place)?;
            }
        }
        let weights = self.weight_factors.iter().map(|w| &w.0);
        unique("weight factor of", weights.clone().map(|w| &w.from))?;
        for weight in weights {
            named(known.as_deref(), std::slice::from_ref(&weight.from)).map_err(missing)?;
            if !not_negative(weight.factor) {
                return Err(invalid("`factor` of a weight cannot be negative."));
            }
        }
        let f = self.factors();
        let factors = [f.overturning, f.sliding, f.uplift, f.bearing];
        if !factors.into_iter().all(positive) {
            return Err(invalid("`resistance_factors` must be strictly positive."));
        }
        if let Some(Object(settlement)) = &self.settlement {
            self.check_settlement(settlement, known.as_deref())
                .map_err(within("settlement".into()))?;
        }
        Ok(())
    }

    fn check_strap(&self, e: &Execution, strap: &Strap) -> EResult<()> {
        for id in &strap.footings {
            let footing = self.footing(id)?;
            if !footing.more_nodes.is_empty() {
                return Err(invalid(format!(
                    "footing {id} has several columns, and a strap joins footings with one."
                )));
            }
            if footing.strip {
                return Err(invalid(format!("footing {id} is a `strip`.")));
            }
        }
        self.check_joined(e, &[strap])
    }

    /// The geometry of some straps with their footings, whatever the loads.
    fn check_joined(&self, e: &Execution, straps: &[&Strap]) -> EResult<()> {
        let seen = |footing: &&Footing| {
            let about = place(e, footing.node)?;
            let none = Load {
                n: 0.0,
                mx: 0.0,
                my: 0.0,
                about: [about[0], about[1]],
            };
            footing.strapped(e, none, [0.0; 2], 0.0)
        };
        let (footings, lines) = self.joined(straps)?;
        let footings = footings.iter().map(seen).collect::<EResult<Vec<_>>>()?;
        Straps::new(&footings, &lines).map(|_| ())
    }

    /// The footings of some straps, once each, and the lines of the straps between them.
    pub fn joined(&self, straps: &[&Strap]) -> EResult<(Vec<&Footing>, Vec<StrapLine>)> {
        let mut footings: Vec<&Footing> = Vec::new();
        let mut lines = Vec::with_capacity(straps.len());
        for strap in straps {
            let mut ends = [0; 2];
            for (id, end) in strap.footings.iter().zip(&mut ends) {
                let known = footings.iter().position(|f| f.id == *id);
                *end = known.unwrap_or(footings.len());
                if known.is_none() {
                    footings.push(self.footing(id)?);
                }
            }
            lines.push(StrapLine {
                footings: ends,
                weight: strap.weight,
            });
        }
        Ok((footings, lines))
    }

    /// The straps of a footing.
    pub fn straps_of<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a Strap> {
        self.straps.iter().map(|s| &s.0).filter(|s| s.joins(id))
    }

    /// The straps of a footing, and those that go on from the footings of the others.
    pub fn group<'a>(&'a self, id: &'a str) -> Vec<&'a Strap> {
        let mut found: Vec<&Strap> = self.straps_of(id).collect();
        let mut next = 0;
        while let Some(strap) = found.get(next).copied() {
            next += 1;
            for id in &strap.footings {
                for other in self.straps_of(id) {
                    if !found.iter().any(|s| s.id == other.id) {
                        found.push(other);
                    }
                }
            }
        }
        found
    }

    pub fn strap(&self, id: &str) -> EResult<&Strap> {
        let found = self.straps.iter().find(|s| s.0.id == id);
        let found = found.ok_or_else(|| missing(format!("strap {id} is missing.")))?;
        Ok(&found.0)
    }

    fn check_settlement(&self, settlement: &Settlement, known: Option<&[&str]>) -> EResult<()> {
        if settlement.service.is_empty() {
            return Err(invalid("it needs `service`."));
        }
        named(known, &settlement.service).map_err(missing)?;
        if self.footings.is_empty() {
            return Err(invalid(
                "it is that of `footings`; a group of piles has `settlement` in its `block`.",
            ));
        }
        let profile = settlement.profile(0.0);
        engine_geo::settlement::Ground::new(settlement.layers()?, &profile, 0.0)?;
        for Object(footing) in &self.footings {
            let place = within(format!("footing {}", footing.id));
            if footing.overburden.is_none() {
                return Err(place(invalid("it needs `overburden`.")));
            }
            if footing.strip && footing.strip_length.is_none() {
                return Err(place(invalid(
                    "a `strip` has no length, and its settlement depends on it: give `strip_length`.",
                )));
            }
            if footing.sides().map_err(&place)?.is_none() {
                let text = "its sides must be parallel to X and Y.";
                return Err(place(invalid(text)));
            }
        }
        Ok(())
    }
}

pub(crate) fn validate(e: &Execution) -> EResult<()> {
    let Some(options) = &e.foundations else {
        return Ok(());
    };
    if !e.allow_experimental {
        return Err(EngineError::new(
            "ENG-E-0013",
            "`foundations` is experimental: it needs options.allow_experimental = true.",
        ));
    }
    if e.model.nodes.iter().any(|n| n.dim != Dim::D3) {
        return Err(invalid("`foundations` needs a model in space."));
    }
    options.check(e).map_err(within("foundations".into()))
}
