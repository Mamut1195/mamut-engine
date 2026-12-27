//! `soilTests`: from field and laboratory tests to the data of a calculation.
//!
//! Here are the input and its results, with [`engine_geo::soil_tests`]; [`crate::run`] only
//! writes them. The method needs no structure. Every value says where it comes from, and a
//! correlation is used only if the caller names it.
use crate::analysis_input::Analysis;
use crate::concrete_sections::{unique, within};
use crate::extensions::{nonempty, optional};
use crate::input::{Execution, Object};
use crate::liquefaction::Ground;
use crate::retaining_walls::{check_not_negative, check_positive, invalid, missing};
use engine_core::{EResult, EngineError};
use engine_geo::soil_tests::classification::{aashto, proportions, unified, Grading, Limits};
use engine_geo::soil_tests::correlations::{self as by, Bound, Deposit};
use engine_geo::soil_tests::cpt::{self, Behaviour, Normalized};
use engine_geo::soil_tests::laboratory::{direct_shear, triaxial, Oedometer};
use engine_geo::soil_tests::phases::{relative_density, Known};
use engine_geo::soil_tests::{spt, Estimate, Quantity};
use serde::Deserialize;
use serde_json::{json, Value};

/// N/m³, as elsewhere in the engine for fresh water.
const WATER: f64 = 9810.0;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Options {
    #[serde(default, deserialize_with = "optional")]
    water_unit_weight: Option<f64>,
    #[serde(default)]
    grounds: Vec<Object<NamedGround>>,
    #[serde(default)]
    samples: Vec<Object<Sample>>,
    #[serde(default)]
    blow_counts: Vec<Object<BlowCount>>,
    #[serde(default)]
    cones: Vec<Object<Cone>>,
    #[serde(default)]
    shear_waves: Vec<Object<ShearWave>>,
    #[serde(default)]
    oedometers: Vec<Object<OedometerTest>>,
    #[serde(default)]
    shear_strengths: Vec<Object<ShearStrength>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NamedGround {
    #[serde(deserialize_with = "nonempty")]
    id: String,
    profile: Object<Ground>,
}

/// Fractions, N/m³ and Pa.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sample {
    #[serde(deserialize_with = "nonempty")]
    id: String,
    #[serde(default, deserialize_with = "optional")]
    water_content: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    specific_gravity: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    void_ratio: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    saturation: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    unit_weight: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    dry_unit_weight: Option<f64>,
    /// Least and greatest void ratios.
    #[serde(default, deserialize_with = "optional")]
    void_range: Option<[f64; 2]>,
    /// Size, m, and fraction finer.
    #[serde(default)]
    sieves: Vec<[f64; 2]>,
    #[serde(default, deserialize_with = "optional")]
    liquid_limit: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    plastic_limit: Option<f64>,
    #[serde(default)]
    organic: bool,
    #[serde(default, deserialize_with = "optional")]
    effective_stress: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    mean_stress: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    overconsolidation: Option<f64>,
    #[serde(default)]
    correlations: Vec<String>,
    /// Fields above that nobody measured.
    #[serde(default)]
    assumed: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BlowCount {
    #[serde(deserialize_with = "nonempty")]
    id: String,
    /// Per 0.3 m, as counted.
    blows: f64,
    energy_ratio: f64,
    #[serde(default, deserialize_with = "optional")]
    rod_length: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    borehole_diameter: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    rod_factor: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    borehole_factor: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    sampler_factor: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    ground: Option<String>,
    #[serde(default, deserialize_with = "optional")]
    depth: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    effective_stress: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    overburden: Option<String>,
    #[serde(default, deserialize_with = "optional")]
    fines: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    mean_size: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    age: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    overconsolidation: Option<f64>,
    #[serde(default)]
    correlations: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cone {
    #[serde(deserialize_with = "nonempty")]
    id: String,
    tip: f64,
    sleeve: f64,
    #[serde(default, deserialize_with = "optional")]
    pore: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    area_ratio: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    ground: Option<String>,
    #[serde(default, deserialize_with = "optional")]
    depth: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    total_stress: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    effective_stress: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    constant_volume_angle: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    cone_factor: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    specific_gravity: Option<f64>,
    #[serde(default)]
    correlations: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ShearWave {
    #[serde(deserialize_with = "nonempty")]
    id: String,
    velocity: f64,
    /// kg/m³.
    #[serde(default, deserialize_with = "optional")]
    density: Option<f64>,
    #[serde(default)]
    correlations: Vec<String>,
}

/// Rows of effective stress, Pa, and void ratio.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OedometerTest {
    #[serde(deserialize_with = "nonempty")]
    id: String,
    recompression: Vec<[f64; 2]>,
    compression: Vec<[f64; 2]>,
    #[serde(default)]
    swelling: Vec<[f64; 2]>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ShearStrength {
    #[serde(deserialize_with = "nonempty")]
    id: String,
    kind: String,
    specimens: Vec<[f64; 2]>,
    #[serde(default)]
    cohesionless: bool,
}

/// Name and dimension of a quantity.
fn named(quantity: Quantity) -> (&'static str, &'static str) {
    match quantity {
        Quantity::FrictionAngle => ("friction_angle", "angle"),
        Quantity::UndrainedStrength => ("undrained_strength", "stress"),
        Quantity::RelativeDensity => ("relative_density", "ratio"),
        Quantity::ShearWaveVelocity => ("shear_wave_velocity", "velocity"),
        Quantity::ShearModulus => ("shear_modulus", "stress"),
        Quantity::YoungModulus => ("young_modulus", "stress"),
        Quantity::ConstrainedModulus => ("constrained_modulus", "stress"),
        Quantity::Preconsolidation => ("preconsolidation", "stress"),
        Quantity::CompressionIndex => ("compression_index", "ratio"),
        Quantity::RecompressionIndex => ("recompression_index", "ratio"),
        Quantity::UnitWeight => ("unit_weight", "unit_weight"),
        Quantity::Blows => ("n60", "ratio"),
    }
}

/// Values of a test, in the order found.
struct Found(Vec<Value>);

impl Found {
    fn add(&mut self, quantity: &str, value: f64, dimension: &str, origin: &str) {
        self.0.push(
            json!({"quantity": quantity, "value": value, "dimension": dimension,
            "origin": origin}),
        );
    }

    fn some(&mut self, quantity: &str, value: Option<f64>, dimension: &str, origin: &str) {
        if let Some(value) = value {
            self.add(quantity, value, dimension, origin);
        }
    }

    /// Runs the correlations named, each once.
    fn estimate(
        &mut self,
        names: &[String],
        known: &[&str],
        run: impl Fn(&str) -> EResult<Estimate>,
    ) -> EResult<()> {
        unique("correlation", names.iter())?;
        for name in names {
            if !known.contains(&name.as_str()) {
                return Err(invalid(format!(
                    "correlation {name} is not for this test; it takes {}.",
                    known.join(", ")
                )));
            }
            let e = run(name).map_err(within(format!("correlation {name}")))?;
            let (quantity, dimension) = named(e.quantity);
            let mut value = json!({"quantity": quantity, "value": e.value,
                "dimension": dimension, "origin": "estimated", "correlation": name,
                "range": e.range});
            if let Some(inside) = e.in_range {
                value["in_range"] = json!(inside);
            }
            self.0.push(value);
        }
        Ok(())
    }
}

fn need(value: Option<f64>, name: &str) -> EResult<f64> {
    value.ok_or_else(|| missing(format!("it needs `{name}`.")))
}

impl Sample {
    fn given(&self) -> [(&'static str, Option<f64>, &'static str); 6] {
        [
            ("water_content", self.water_content, "ratio"),
            ("specific_gravity", self.specific_gravity, "ratio"),
            ("void_ratio", self.void_ratio, "ratio"),
            ("saturation", self.saturation, "ratio"),
            ("unit_weight", self.unit_weight, "unit_weight"),
            ("dry_unit_weight", self.dry_unit_weight, "unit_weight"),
        ]
    }

    fn origin(&self, name: &str) -> &'static str {
        if self.assumed.iter().any(|a| a == name) {
            "assumed"
        } else {
            "measured"
        }
    }

    fn check_assumed(&self) -> EResult<()> {
        let limits = [
            ("liquid_limit", self.liquid_limit, ""),
            ("plastic_limit", self.plastic_limit, ""),
        ];
        for name in &self.assumed {
            let mut fields = self.given().into_iter().chain(limits);
            if !fields.any(|(field, value, _)| field == name && value.is_some()) {
                return Err(invalid(format!(
                    "`assumed` names {name}, which is not one of the weights, contents, or limits given."
                )));
            }
        }
        Ok(())
    }

    fn solve(&self, water: f64) -> EResult<Value> {
        self.check_assumed()?;
        let known = Known {
            water_content: self.water_content,
            specific_gravity: self.specific_gravity,
            void_ratio: self.void_ratio,
            saturation: self.saturation,
            unit_weight: self.unit_weight,
            dry_unit_weight: self.dry_unit_weight,
        };
        let phases = known.solve(water)?;
        let all = phases.known;
        let found_values = [
            all.water_content,
            all.specific_gravity,
            all.void_ratio,
            all.saturation,
            all.unit_weight,
            all.dry_unit_weight,
        ];
        let mut found = Found(vec![]);
        for ((name, given, dimension), value) in self.given().into_iter().zip(found_values) {
            let origin = match given {
                Some(_) => self.origin(name),
                None => "calculated",
            };
            found.some(name, value, dimension, origin);
        }
        let more = "calculated";
        found.some("porosity", phases.porosity, "ratio", more);
        let full = phases.saturated_unit_weight;
        found.some("saturated_unit_weight", full, "unit_weight", more);
        if let Some(range) = self.void_range {
            let e = need(all.void_ratio, "void_ratio, or data that give it,")?;
            found.add(
                "relative_density",
                relative_density(e, range)?,
                "ratio",
                more,
            );
        }
        let limits = match (self.liquid_limit, self.plastic_limit) {
            (Some(liquid), Some(plastic)) => Some(Limits { liquid, plastic }),
            (None, None) => None,
            _ => {
                return Err(missing(
                    "the liquid and plastic limits go together; a soil that is not plastic has neither.",
                ))
            }
        };
        if let Some(l) = limits {
            // Also checks them when there are no sieves.
            if !(l.liquid.is_finite() && l.liquid > 0.0 && l.plastic >= 0.0) || l.plastic > l.liquid
            {
                return Err(invalid(
                    "`liquid_limit` must be positive and `plastic_limit` from 0 to it; both are fractions.",
                ));
            }
            for (name, value) in [("liquid_limit", l.liquid), ("plastic_limit", l.plastic)] {
                found.add(name, value, "ratio", self.origin(name));
            }
            found.add("plasticity_index", l.plasticity(), "ratio", more);
            if let Some(w) = all.water_content.filter(|_| l.plasticity() > 0.0) {
                let index = (w - l.plastic) / l.plasticity();
                found.add("liquidity_index", index, "ratio", more);
            }
        }
        let mut result = json!({"test": self.id, "kind": "sample"});
        if self.sieves.is_empty() {
            if self.organic {
                return Err(missing(
                    "`organic` is for the group of the soil, which needs `sieves`.",
                ));
            }
        } else {
            let grading = Grading::new(self.sieves.clone())?;
            let parts = proportions(&grading)?;
            for (name, value) in [
                ("gravel", parts.gravel),
                ("sand", parts.sand),
                ("fines", parts.fines),
            ] {
                found.add(name, value, "ratio", more);
            }
            if let Some(shape) = parts.shape {
                found.add("uniformity", shape.uniformity, "ratio", more);
                found.add("curvature", shape.curvature, "ratio", more);
            }
            let (one, other) = (
                unified(&grading, limits, self.organic)?,
                aashto(&grading, limits)?,
            );
            result["unified"] = json!({"symbol": one.symbol, "name": one.name});
            result["aashto"] = json!({"group": other.group, "index": other.index});
        }
        const KNOWN: [&str; 5] = [
            "tiwari_ajmera",
            "sorensen_okkels",
            "sorensen_okkels_low",
            "jamiolkowski",
            "hardin",
        ];
        let plasticity = || {
            limits
                .map(|l| l.plasticity())
                .ok_or_else(|| missing("it needs `liquid_limit` and `plastic_limit`."))
        };
        let ratio = || need(self.overconsolidation, "overconsolidation");
        found.estimate(&self.correlations, &KNOWN, |name| match name {
            "tiwari_ajmera" => by::tiwari_ajmera(plasticity()?),
            "sorensen_okkels" => by::sorensen_okkels(plasticity()?, Bound::Mean),
            "sorensen_okkels_low" => by::sorensen_okkels(plasticity()?, Bound::Low),
            "jamiolkowski" => {
                by::jamiolkowski(need(self.effective_stress, "effective_stress")?, ratio()?)
            }
            _ => by::hardin(
                need(self.mean_stress, "mean_stress")?,
                need(all.void_ratio, "void_ratio, or data that give it,")?,
                ratio()?,
                plasticity()?,
            ),
        })?;
        result["values"] = json!(found.0);
        Ok(result)
    }
}

/// Total and effective stresses, given or from the ground at a depth.
fn stresses(
    grounds: &[Object<NamedGround>],
    ground: Option<&String>,
    depth: Option<f64>,
    given: [Option<f64>; 2],
) -> EResult<[Option<f64>; 2]> {
    let (Some(id), Some(depth)) = (ground, depth) else {
        return if ground.is_some() || depth.is_some() {
            Err(missing("`ground` and `depth` go together."))
        } else {
            Ok(given)
        };
    };
    let Some(Object(ground)) = grounds.iter().find(|g| g.0.id == *id) else {
        return Err(invalid(format!("`ground` {id} is not in `grounds`.")));
    };
    let [total, effective] = ground.profile.0.vertical(depth)?;
    Ok([given[0].or(Some(total)), given[1].or(Some(effective))])
}

const NO_STRESS: &str = "it needs `effective_stress`, or `ground` and `depth`.";

impl BlowCount {
    fn solve(&self, grounds: &[Object<NamedGround>]) -> EResult<Value> {
        let given = [None, self.effective_stress];
        let [_, effective] = stresses(grounds, self.ground.as_ref(), self.depth, given)?;
        check_not_negative(&[("blows", self.blows)])?;
        check_positive(&[
            ("energy_ratio", self.energy_ratio),
            ("rod_factor", self.rod_factor.unwrap_or(1.0)),
            ("borehole_factor", self.borehole_factor.unwrap_or(1.0)),
            ("sampler_factor", self.sampler_factor.unwrap_or(1.0)),
            ("effective_stress", effective.unwrap_or(1.0)),
        ])?;
        if self.energy_ratio > 1.5 {
            return Err(invalid(
                "`energy_ratio` is a fraction, such as 0.6; divide a percentage by 100.",
            ));
        }
        if self.rod_factor.and(self.rod_length).is_some()
            || self.borehole_factor.and(self.borehole_diameter).is_some()
        {
            return Err(invalid(
                "give `rod_length` or `rod_factor`, and `borehole_diameter` or `borehole_factor`, not both.",
            ));
        }
        let rods = match self.rod_length {
            Some(length) => spt::rod_factor(length)?,
            None => self.rod_factor.unwrap_or(1.0),
        };
        let hole = match self.borehole_diameter {
            Some(diameter) => spt::borehole_factor(diameter)?,
            None => self.borehole_factor.unwrap_or(1.0),
        };
        let sampler = self.sampler_factor.unwrap_or(1.0);
        let n60 = self.blows * (self.energy_ratio / 0.6) * hole * rods * sampler;
        let mut found = Found(vec![]);
        found.add("blows", self.blows, "ratio", "measured");
        found.add("n60", n60, "ratio", "calculated");
        let stress = || effective.ok_or_else(|| missing(NO_STRESS));
        let corrected = match self.overburden.as_deref() {
            None => None,
            Some("liao_whitman") => Some((n60 * spt::liao_whitman(stress()?), None)),
            Some("boulanger_idriss") => {
                let fines = need(self.fines, "fines")?;
                let [n1, clean] = spt::boulanger_idriss(stress()?, n60, fines)?;
                Some((n1, Some(clean)))
            }
            Some(other) => {
                return Err(invalid(format!(
                    "`overburden` {other} is not liao_whitman or boulanger_idriss."
                )))
            }
        };
        if let Some((n1, clean)) = corrected {
            found.add("n1_60", n1, "ratio", "calculated");
            found.some("n1_60_clean_sand", clean, "ratio", "calculated");
        }
        let n1 = || {
            corrected
                .map(|c| c.0)
                .ok_or_else(|| missing("it needs `overburden`, which corrects the blows."))
        };
        const KNOWN: [&str; 5] = [
            "hatanaka_uchida",
            "kulhawy_mayne",
            "wair",
            "wair_clay",
            "wair_sand",
        ];
        found.estimate(&self.correlations, &KNOWN, |name| match name {
            "hatanaka_uchida" => by::hatanaka_uchida(n1()?),
            "kulhawy_mayne" => by::kulhawy_mayne_blows(
                n1()?,
                &Deposit {
                    mean_size: need(self.mean_size, "mean_size")?,
                    age: need(self.age, "age")?,
                    overconsolidation: need(self.overconsolidation, "overconsolidation")?,
                },
            ),
            "wair" => by::wair_blows(n60, stress()?, by::Ground::Any),
            "wair_clay" => by::wair_blows(n60, stress()?, by::Ground::Clay),
            _ => by::wair_blows(n60, stress()?, by::Ground::Sand),
        })?;
        Ok(json!({"test": self.id, "kind": "blow_count", "values": found.0}))
    }
}

impl Cone {
    fn solve(&self, grounds: &[Object<NamedGround>], water: f64) -> EResult<Value> {
        let given = [self.total_stress, self.effective_stress];
        let [Some(total), Some(effective)] =
            stresses(grounds, self.ground.as_ref(), self.depth, given)?
        else {
            return Err(missing(
                "it needs `total_stress` and `effective_stress`, or `ground` and `depth`.",
            ));
        };
        let area_ratio = match (self.pore, self.area_ratio) {
            (Some(_), None) => {
                return Err(missing(
                    "with `pore` it needs `area_ratio`, that of the cone, to correct the tip.",
                ))
            }
            (_, ratio) => ratio.unwrap_or(1.0),
        };
        let cone = cpt::Cone {
            tip: self.tip,
            sleeve: self.sleeve,
            pore: self.pore,
            area_ratio,
            total_stress: total,
            effective_stress: effective,
        };
        let n = cone.normalized()?;
        let mut found = Found(vec![]);
        found.add("tip", self.tip, "stress", "measured");
        found.add("sleeve", self.sleeve, "stress", "measured");
        found.some("pore", self.pore, "stress", "measured");
        for (name, value, dimension) in [
            ("total_tip", n.total_tip, "stress"),
            ("normalized_tip", n.tip, "ratio"),
            ("friction_ratio", n.friction, "ratio"),
            ("stress_exponent", n.exponent, "ratio"),
            ("behaviour_index", n.index, "ratio"),
        ] {
            found.add(name, value, dimension, "calculated");
        }
        found.some("pore_ratio", n.pore_ratio, "ratio", "calculated");
        const KNOWN: [&str; 16] = [
            "robertson_campanella",
            "kulhawy_mayne_friction",
            "robertson_friction",
            "mayne_friction",
            "cone_factor",
            "robertson_strength",
            "mayne_peuchen",
            "kulhawy_mayne_preconsolidation",
            "robertson_yield",
            "robertson_density",
            "robertson_cabal",
            "robertson_constrained",
            "robertson_young",
            "robertson_velocity",
            "mayne_velocity",
            "robertson_blows",
        ];
        found.estimate(&self.correlations, &KNOWN, |name| {
            self.estimate(name, &n, effective, water)
        })?;
        let behaviour = match n.behaviour() {
            Behaviour::GravellySand => "gravelly_sand",
            Behaviour::Sand => "sand",
            Behaviour::SandMixture => "sand_mixture",
            Behaviour::SiltMixture => "silt_mixture",
            Behaviour::Clay => "clay",
            Behaviour::Organic => "organic",
        };
        Ok(json!({"test": self.id, "kind": "cone", "behaviour": behaviour, "values": found.0}))
    }

    fn estimate(&self, name: &str, n: &Normalized, stress: f64, water: f64) -> EResult<Estimate> {
        match name {
            "robertson_campanella" => by::robertson_campanella(n, stress),
            "kulhawy_mayne_friction" => by::kulhawy_mayne_friction(n),
            "robertson_friction" => by::robertson_friction(
                n,
                need(self.constant_volume_angle, "constant_volume_angle")?,
            ),
            "mayne_friction" => by::mayne_friction(n, stress),
            "cone_factor" => by::cone_factor(n, need(self.cone_factor, "cone_factor")?),
            "robertson_strength" => by::robertson_strength(n),
            "mayne_peuchen" => by::mayne_peuchen(n),
            "kulhawy_mayne_preconsolidation" => by::kulhawy_mayne_preconsolidation(n, stress),
            "robertson_yield" => by::robertson_yield(n, stress),
            "robertson_density" => by::robertson_density(n),
            "robertson_cabal" => {
                let gravity = need(self.specific_gravity, "specific_gravity")?;
                by::robertson_cabal(n, self.sleeve, gravity, water)
            }
            "robertson_constrained" => by::robertson_constrained(n, stress),
            "robertson_young" => by::robertson_young(n),
            "robertson_velocity" => by::robertson_velocity(n),
            "mayne_velocity" => by::mayne_velocity(self.sleeve),
            _ => by::robertson_blows(n),
        }
    }
}

impl ShearWave {
    fn solve(&self) -> EResult<Value> {
        check_positive(&[
            ("velocity", self.velocity),
            ("density", self.density.unwrap_or(1.0)),
        ])?;
        let mut found = Found(vec![]);
        found.add("shear_wave_velocity", self.velocity, "velocity", "measured");
        let modulus = self.density.map(|d| d * self.velocity * self.velocity);
        found.some("shear_modulus", modulus, "stress", "calculated");
        found.estimate(&self.correlations, &["dickenson"], |_| {
            by::dickenson(self.velocity)
        })?;
        Ok(json!({"test": self.id, "kind": "shear_wave", "values": found.0}))
    }
}

impl OedometerTest {
    fn solve(&self) -> EResult<Value> {
        let test = Oedometer {
            recompression: &self.recompression,
            compression: &self.compression,
            swelling: &self.swelling,
        };
        let c = test.solve()?;
        let mut found = Found(vec![]);
        let mut branch = |index: &str, fit: &str, b: engine_geo::soil_tests::laboratory::Branch| {
            found.add(index, b.index, "ratio", "fitted");
            found.add(fit, b.fit, "ratio", "calculated");
        };
        branch("compression_index", "compression_fit", c.compression);
        branch("recompression_index", "recompression_fit", c.recompression);
        if let Some(swelling) = c.swelling {
            branch("swelling_index", "swelling_fit", swelling);
        }
        found.add("preconsolidation", c.preconsolidation, "stress", "fitted");
        Ok(json!({"test": self.id, "kind": "oedometer", "values": found.0}))
    }
}

impl ShearStrength {
    fn solve(&self) -> EResult<Value> {
        let fit = match self.kind.as_str() {
            "direct" => direct_shear,
            "triaxial" => triaxial,
            other => {
                return Err(invalid(format!(
                    "`kind` {other} is not direct or triaxial."
                )))
            }
        };
        let strength = fit(&self.specimens, self.cohesionless)?;
        let mut found = Found(vec![]);
        let origin = if self.cohesionless {
            "assumed"
        } else {
            "fitted"
        };
        found.add("cohesion", strength.cohesion, "stress", origin);
        found.add("friction_angle", strength.friction_angle, "angle", "fitted");
        found.add("strength_fit", strength.fit, "ratio", "calculated");
        Ok(json!({"test": self.id, "kind": "shear_strength", "values": found.0}))
    }
}

impl Options {
    fn tests(&self) -> usize {
        self.samples.len()
            + self.blow_counts.len()
            + self.cones.len()
            + self.shear_waves.len()
            + self.oedometers.len()
            + self.shear_strengths.len()
    }

    /// Values that the results will have at most, for the limit on their memory.
    pub fn rows(&self) -> usize {
        self.tests().saturating_mul(24)
    }

    fn check(&self) -> EResult<()> {
        if self.tests() == 0 {
            return Err(missing(
                "it needs `samples`, `blow_counts`, `cones`, `shear_waves`, `oedometers`, or `shear_strengths`.",
            ));
        }
        unique("ground", self.grounds.iter().map(|g| &g.0.id))?;
        let ids = (self.samples.iter().map(|t| &t.0.id))
            .chain(self.blow_counts.iter().map(|t| &t.0.id))
            .chain(self.cones.iter().map(|t| &t.0.id))
            .chain(self.shear_waves.iter().map(|t| &t.0.id))
            .chain(self.oedometers.iter().map(|t| &t.0.id))
            .chain(self.shear_strengths.iter().map(|t| &t.0.id));
        unique("test", ids)
    }
}

/// Results of all the tests, by kinds and in the order given. `tick` runs before each one.
pub(crate) fn solve<E: From<EngineError>>(
    options: &Options,
    tick: &mut dyn FnMut() -> Result<(), E>,
) -> Result<Vec<Value>, E> {
    let water = options.water_unit_weight.unwrap_or(WATER);
    let grounds = &options.grounds;
    let mut results = Vec::with_capacity(options.tests());
    let mut each = |id: &str, found: &dyn Fn() -> EResult<Value>| {
        tick()?;
        results.push(found().map_err(within(format!("test {id}")))?);
        Ok::<(), E>(())
    };
    for Object(t) in &options.samples {
        each(&t.id, &|| t.solve(water))?;
    }
    for Object(t) in &options.blow_counts {
        each(&t.id, &|| t.solve(grounds))?;
    }
    for Object(t) in &options.cones {
        each(&t.id, &|| t.solve(grounds, water))?;
    }
    for Object(t) in &options.shear_waves {
        each(&t.id, &|| t.solve())?;
    }
    for Object(t) in &options.oedometers {
        each(&t.id, &|| t.solve())?;
    }
    for Object(t) in &options.shear_strengths {
        each(&t.id, &|| t.solve())?;
    }
    Ok(results)
}

pub(crate) fn validate(e: &Execution) -> EResult<()> {
    let Some(Analysis::SoilTests {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Ok(());
    };
    e.without_structure("soilTests")?;
    let all = || {
        options.check()?;
        solve::<EngineError>(options, &mut || Ok(())).map(|_| ())
    };
    all().map_err(within("soilTests".into()))
}
