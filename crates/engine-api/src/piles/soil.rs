//! Ground of `piles`: its layers, the methods of capacity that they give data for, and their
//! p-y and t-z curves.
use super::{invalid, missing};
use crate::concrete_sections::within;
use crate::extensions::{nonempty, optional};
use crate::foundations::{not_negative, positive, Consolidation};
use crate::input::Object;
use engine_core::{EResult, EngineError};
use engine_geo::pile::capacity::cpt::{self, Reading, Sounding};
use engine_geo::pile::capacity::effective_stress::{self, Overburden};
use engine_geo::pile::capacity::spt::{self, BrownLine, Displacement, Grain};
use engine_geo::pile::capacity::{total_stress, Friction, Water};
use engine_geo::pile::curves;
use engine_geo::py::{self, MatlockParams, PyCurve, ReeseParams};
use engine_geo::settlement::Compressibility;
use engine_geo::tz::{self, ApiTzParams, TzCurve, UserTraction};
use engine_geo::{Parameter, Provenance, StratifiedProfile};
use serde::Deserialize;

/// Active part of K0 in the curves of Reese: 0.4, of its authors.
const REESE_K0: f64 = 0.4;

/// Layers from the ground surface down. All depths are from that surface.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Soil {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub layers: Vec<Object<Layer>>,
    #[serde(default, deserialize_with = "optional")]
    water_depth: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    water_unit_weight: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    cone: Option<Object<Cone>>,
}

/// Cone penetration test.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cone {
    #[serde(default, deserialize_with = "optional")]
    area_ratio: Option<f64>,
    /// Depth, m, cone stress, sleeve friction, and pore pressure behind the cone, Pa.
    readings: Vec<[f64; 4]>,
}

/// Each method takes the data that it needs from here.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Layer {
    thickness: f64,
    unit_weight: f64,
    #[serde(default, deserialize_with = "optional")]
    saturated_unit_weight: Option<f64>,
    /// At its top and at its bottom, Pa.
    #[serde(default, deserialize_with = "optional")]
    undrained_strength: Option<[f64; 2]>,
    #[serde(default, deserialize_with = "optional")]
    friction_angle: Option<f64>,
    /// Shaft friction in tension over that in compression.
    #[serde(default, deserialize_with = "optional")]
    tension_ratio: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    alpha: Option<Object<Alpha>>,
    #[serde(default, deserialize_with = "optional")]
    beta: Option<Object<Beta>>,
    #[serde(default, deserialize_with = "optional")]
    meyerhof: Option<Object<Meyerhof>>,
    #[serde(default, deserialize_with = "optional")]
    brown: Option<Object<Brown>>,
    #[serde(default, deserialize_with = "optional")]
    eslami_fellenius: Option<Object<EslamiFellenius>>,
    #[serde(default, deserialize_with = "optional")]
    nottingham_schmertmann: Option<Object<NottinghamSchmertmann>>,
    /// Strength of the ground against itself on the sides of a block, Pa; without it, the
    /// undrained one.
    #[serde(default, deserialize_with = "optional")]
    side_resistance: Option<[f64; 2]>,
    #[serde(default, deserialize_with = "optional")]
    consolidation: Option<Object<Consolidation>>,
    #[serde(default, deserialize_with = "optional")]
    p_y: Option<Object<Lateral>>,
    #[serde(default, deserialize_with = "optional")]
    t_z: Option<Object<Shear>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Alpha {
    adhesion: f64,
    /// Nc, for a toe in this layer.
    #[serde(default, deserialize_with = "optional")]
    bearing_factor: Option<f64>,
}

/// Either `beta`, or the two that make it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Beta {
    #[serde(default, deserialize_with = "optional")]
    beta: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    earth_pressure: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    interface_angle: Option<f64>,
    /// Pa.
    #[serde(default, deserialize_with = "optional")]
    limit: Option<f64>,
    /// Nq, for a toe in this layer.
    #[serde(default, deserialize_with = "optional")]
    bearing_factor: Option<f64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Meyerhof {
    /// Corrected for the overburden.
    blows: f64,
    /// `sand` or `silt`, for a toe in this layer.
    #[serde(default, deserialize_with = "optional")]
    ground: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Brown {
    /// At 60 % of the energy.
    blows: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EslamiFellenius {
    /// Cs of the authors.
    coefficient: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NottinghamSchmertmann {
    /// Of the shaft resistance to the sleeve friction.
    ratio: f64,
    /// `sand` or `clay`.
    ground: String,
}

/// p-y curves by `kind`: `matlock`, `reese`, or `points`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Lateral {
    kind: String,
    #[serde(default, deserialize_with = "optional")]
    epsilon_50: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    j: Option<f64>,
    /// N/m³.
    #[serde(default, deserialize_with = "optional")]
    subgrade_modulus: Option<f64>,
    /// Depth over width, and the A and B of the authors.
    #[serde(default, deserialize_with = "optional")]
    factors: Option<Vec<[f64; 3]>>,
    /// Displacement, m, and resistance at the top and at the bottom of the layer, N/m.
    #[serde(default, deserialize_with = "optional")]
    points: Option<Vec<[f64; 3]>>,
}

/// Shape of the t-z curves by `kind`: `sand`, `clay`, or `points`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Shear {
    kind: String,
    /// Movement at the peak, m.
    #[serde(default, deserialize_with = "optional")]
    peak: Option<f64>,
    /// Residual friction over the largest one.
    #[serde(default, deserialize_with = "optional")]
    residual: Option<f64>,
    /// Movement, m, and part of the friction.
    #[serde(default, deserialize_with = "optional")]
    points: Option<Vec<[f64; 2]>>,
}

/// Capacity of a pile by the methods chosen: one for every layer, or one for each.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Estimate {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub shaft: Vec<String>,
    /// Without it the toe does not count.
    #[serde(default, deserialize_with = "optional")]
    toe: Option<String>,
    /// Below it the overburden stays, in `beta`, m.
    #[serde(default, deserialize_with = "optional")]
    critical_depth: Option<f64>,
    /// Largest unit resistance of the toe, Pa.
    #[serde(default, deserialize_with = "optional")]
    toe_limit: Option<f64>,
    /// `large` or `small`, for `meyerhof`.
    #[serde(default, deserialize_with = "optional")]
    displacement: Option<String>,
    /// Of the installation, on the shaft and on the toe, for `brown`.
    #[serde(default, deserialize_with = "optional")]
    installation: Option<[f64; 2]>,
    /// Widths over the toe that count in `eslami_fellenius`.
    #[serde(default, deserialize_with = "optional")]
    widths_above: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pub resistance_factors: Option<Object<EstimateFactors>>,
    /// Loads compared; all without it.
    #[serde(default, deserialize_with = "optional")]
    pub loads: Option<Vec<String>>,
}

/// Each is 1 unless given.
#[derive(Clone, Copy, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct EstimateFactors {
    #[serde(deserialize_with = "optional")]
    pub shaft: Option<f64>,
    #[serde(deserialize_with = "optional")]
    pub toe: Option<f64>,
    #[serde(deserialize_with = "optional")]
    pub tension: Option<f64>,
}

/// Unit resistances along a pile.
pub(crate) struct Unit {
    pub compression: Vec<Friction>,
    /// `None` when a layer has no `tension_ratio`.
    pub tension: Option<Vec<Friction>>,
    /// Pa.
    pub toe: f64,
}

/// Part of a layer beside a pile, without the water table inside.
pub(crate) struct Slice<'a> {
    pub index: usize,
    pub layer: &'a Layer,
    /// Of the whole layer, m.
    ends: [f64; 2],
    /// m.
    pub depths: [f64; 2],
    submerged: bool,
}

impl Slice<'_> {
    /// Value at a depth of what goes in a straight line along the layer.
    fn at(&self, [top, bottom]: [f64; 2], depth: f64) -> f64 {
        let [z0, z1] = self.ends;
        top + (bottom - top) * ((depth - z0) / (z1 - z0))
    }
}

fn need<T: Copy>(value: Option<T>, name: &str) -> EResult<T> {
    value.ok_or_else(|| missing(format!("it needs `{name}`.")))
}

fn block<'a, T>(value: &'a Option<Object<T>>, name: &str) -> EResult<&'a T> {
    let found = value.as_ref();
    let found = found.ok_or_else(|| missing(format!("it has no data for `{name}`.")))?;
    Ok(&found.0)
}

impl Beta {
    fn value(&self) -> EResult<f64> {
        match (self.beta, self.earth_pressure, self.interface_angle) {
            (Some(beta), None, None) => Ok(beta),
            (None, Some(k), Some(angle)) => effective_stress::beta(k, angle),
            _ => Err(invalid(
                "`beta` takes either `beta`, or `earth_pressure` and `interface_angle`.",
            )),
        }
    }
}

impl Soil {
    pub fn bottom(&self) -> f64 {
        self.layers.iter().fold(0.0, |sum, l| sum + l.0.thickness)
    }

    pub fn water(&self) -> Option<Water> {
        Some(Water {
            depth: self.water_depth?,
            unit_weight: self.water_unit_weight?,
        })
    }

    /// The layers between two depths, cut at the water table.
    pub fn slices(&self, [from, to]: [f64; 2]) -> Vec<Slice<'_>> {
        let water = self.water_depth.unwrap_or(f64::INFINITY);
        let (mut found, mut top) = (Vec::new(), 0.0);
        for (index, Object(layer)) in self.layers.iter().enumerate() {
            let ends = [top, top + layer.thickness];
            top = ends[1];
            let middle = water.clamp(ends[0], ends[1]);
            for (submerged, a, b) in [(false, ends[0], middle), (true, middle, ends[1])] {
                let depths = [a.max(from), b.min(to)];
                if depths[1] > depths[0] {
                    found.push(Slice {
                        index,
                        layer,
                        ends,
                        depths,
                        submerged,
                    });
                }
            }
        }
        found
    }

    /// The layer under a depth, with its top; the last one at the bottom of the profile.
    fn under(&self, depth: f64) -> EResult<(usize, &Layer, f64)> {
        let mut top = 0.0;
        for (index, Object(layer)) in self.layers.iter().enumerate() {
            let last = index + 1 == self.layers.len();
            if depth < top + layer.thickness || last {
                return Ok((index, layer, top));
            }
            top += layer.thickness;
        }
        Err(invalid("it needs `layers`."))
    }

    pub fn check(&self) -> EResult<()> {
        if self.layers.is_empty() {
            return Err(invalid("it needs `layers`."));
        }
        if self.water_depth.is_some() != self.water_unit_weight.is_some() {
            return Err(missing(
                "`water_depth` and `water_unit_weight` go together.",
            ));
        }
        for (i, Object(layer)) in self.layers.iter().enumerate() {
            let place = within(layer_name(i));
            if !positive(layer.thickness) || !positive(layer.unit_weight) {
                return Err(place(invalid(
                    "`thickness` and `unit_weight` must be strictly positive.",
                )));
            }
            if layer.tension_ratio.is_some_and(|r| !not_negative(r)) {
                return Err(place(invalid("`tension_ratio` cannot be negative.")));
            }
        }
        if let Some(water) = self.water() {
            if !not_negative(water.depth) || !positive(water.unit_weight) {
                return Err(invalid(
                    "`water_depth` cannot be negative, and `water_unit_weight` must be strictly positive.",
                ));
            }
        }
        for slice in self.slices([0.0, self.bottom()]) {
            if slice.submerged {
                let place = within(layer_name(slice.index));
                need(slice.layer.saturated_unit_weight, "saturated_unit_weight").map_err(place)?;
            }
        }
        self.overburden()?;
        if self.cone.is_some() {
            self.sounding()?;
        }
        for (i, Object(layer)) in self.layers.iter().enumerate() {
            let place = within(layer_name(i));
            if layer.t_z.is_some() {
                layer.shape().map_err(&place)?;
            }
            if let Some(Object(consolidation)) = &layer.consolidation {
                consolidation.build().map_err(&place)?;
            }
        }
        Ok(())
    }

    /// Effective vertical stress, exact between its points.
    pub fn overburden(&self) -> EResult<Overburden> {
        // The profile takes kN/m³ and gives kPa.
        let datum = |v: f64| Some(Parameter::new(v, Provenance::Measured));
        let kilo = |v: f64| datum(v / 1e3);
        let bottom = self.bottom();
        let layers = self.layers.iter().map(|Object(l)| {
            engine_geo::Layer::new(
                l.thickness,
                kilo(l.unit_weight),
                l.saturated_unit_weight.and_then(kilo),
            )
        });
        let water = self.water();
        let profile = StratifiedProfile::new(
            layers.collect(),
            datum(water.map_or(bottom, |w| w.depth)),
            kilo(water.map_or(1e4, |w| w.unit_weight)),
        )
        .map_err(|d| EngineError::new(d.code, d.message))?;
        let mut depths = vec![0.0];
        depths.extend(self.slices([0.0, bottom]).iter().map(|s| s.depths[1]));
        Overburden::from_profile(&profile, &depths)
    }

    fn sounding(&self) -> EResult<Sounding> {
        let Some(Object(cone)) = &self.cone else {
            return Err(missing("the soil has no `cone`."));
        };
        let readings = cone
            .readings
            .iter()
            .map(|&[depth, cone, sleeve, pore]| Reading {
                depth,
                cone,
                sleeve,
                pore,
            });
        Sounding::new(readings.collect())
    }

    fn area_ratio(&self) -> EResult<f64> {
        let ratio = self.cone.as_ref().and_then(|c| c.0.area_ratio);
        ratio.ok_or_else(|| missing("`cone` needs `area_ratio`."))
    }

    /// Unit resistances of a pile between two depths by an estimate.
    pub fn unit(&self, depths: [f64; 2], width: f64, estimate: &Estimate) -> EResult<Unit> {
        let toe = depths[1];
        let overburden = match estimate.critical_depth {
            Some(depth) => self
                .overburden()?
                .constant_below(depth)
                .map_err(within("`critical_depth`".into()))?,
            None => self.overburden()?,
        };
        let slices = self.slices(depths);
        let count = slices.last().map_or(0, |s| s.index + 1);
        if estimate.shaft.len() != 1 && estimate.shaft.len() != count {
            return Err(invalid(format!(
                "`shaft` has {} methods; give one for all the layers, or one for each of the {count} from the surface to the toe.",
                estimate.shaft.len()
            )));
        }
        let mut found = Unit {
            compression: Vec::new(),
            tension: Some(Vec::new()),
            toe: 0.0,
        };
        for slice in &slices {
            let method = estimate
                .shaft
                .get(slice.index)
                .unwrap_or(&estimate.shaft[0]);
            let (compression, tension) = self
                .friction(slice, method, width, estimate, &overburden)
                .map_err(within(layer_name(slice.index)))?;
            found.compression.extend(compression);
            found.tension = found.tension.zip(tension).map(|(mut all, more)| {
                all.extend(more);
                all
            });
        }
        if let Some(method) = &estimate.toe {
            let (index, ..) = self.under(toe)?;
            let unit = self
                .toe(method, toe, width, estimate, &overburden)
                .map_err(within(format!("toe in {}", layer_name(index))))?;
            let limit = match estimate.toe_limit {
                Some(limit) if !positive(limit) => {
                    return Err(invalid("`toe_limit` must be strictly positive."))
                }
                limit => limit.unwrap_or(f64::INFINITY),
            };
            found.toe = unit.min(limit);
        }
        Ok(found)
    }

    fn friction(
        &self,
        slice: &Slice<'_>,
        method: &str,
        width: f64,
        estimate: &Estimate,
        overburden: &Overburden,
    ) -> EResult<(Vec<Friction>, Option<Vec<Friction>>)> {
        let (layer, depths) = (slice.layer, slice.depths);
        let pieces = match method {
            "none" => return Ok((vec![], Some(vec![]))),
            "alpha" => {
                let alpha = block(&layer.alpha, method)?;
                let strength = need(layer.undrained_strength, "undrained_strength")?;
                let strength = depths.map(|z| slice.at(strength, z));
                vec![total_stress::shaft(depths, strength, alpha.adhesion)?]
            }
            "beta" => {
                let beta = block(&layer.beta, method)?;
                effective_stress::shaft(overburden, depths, beta.value()?, beta.limit)?
            }
            "meyerhof" => {
                let blows = block(&layer.meyerhof, method)?.blows;
                let displacement = match estimate.displacement.as_deref() {
                    Some("large") => Displacement::Large,
                    Some("small") => Displacement::Small,
                    _ => {
                        return Err(invalid(
                            "`meyerhof` needs `displacement` in its capacity: large or small.",
                        ))
                    }
                };
                vec![Friction::uniform(
                    depths,
                    spt::meyerhof_shaft(blows, displacement)?,
                )]
            }
            "brown" => {
                let blows = block(&layer.brown, method)?.blows;
                let [installation, _] = need(estimate.installation, "installation")?;
                // The author has a line for each sense.
                let by = |line: BrownLine| -> EResult<Vec<Friction>> {
                    let line = BrownLine {
                        installation,
                        ..line
                    };
                    Ok(vec![Friction::uniform(depths, line.shaft(blows)?)])
                };
                return Ok((by(BrownLine::COMPRESSION)?, Some(by(BrownLine::TENSION)?)));
            }
            "eslami_fellenius" => {
                let coefficient = block(&layer.eslami_fellenius, method)?.coefficient;
                self.sounding()?
                    .eslami_fellenius_shaft(depths, self.area_ratio()?, coefficient)?
            }
            "nottingham_schmertmann" => {
                let data = block(&layer.nottingham_schmertmann, method)?;
                let ground = match data.ground.as_str() {
                    "sand" => cpt::Ground::Sand,
                    "clay" => cpt::Ground::Clay,
                    _ => return Err(invalid("`ground` must be sand or clay.")),
                };
                self.sounding()?
                    .nottingham_schmertmann_shaft(depths, width, data.ratio, ground)?
            }
            _ => return Err(unknown(method)),
        };
        let tension = layer.tension_ratio.map(|ratio| {
            let lower = |piece: &Friction| Friction {
                resistance: piece.resistance.map(|r| ratio * r),
                ..*piece
            };
            pieces.iter().map(lower).collect()
        });
        Ok((pieces, tension))
    }

    /// Unit resistance of a toe. Between two layers it is in the lower one.
    fn toe(
        &self,
        method: &str,
        depth: f64,
        width: f64,
        estimate: &Estimate,
        overburden: &Overburden,
    ) -> EResult<f64> {
        let (index, layer, top) = self.under(depth)?;
        match method {
            "alpha" => {
                let nc = need(
                    block(&layer.alpha, method)?.bearing_factor,
                    "alpha.bearing_factor",
                )?;
                let [su0, su1] = need(layer.undrained_strength, "undrained_strength")?;
                let strength = su0 + (su1 - su0) * ((depth - top) / layer.thickness);
                total_stress::toe(strength, nc)
            }
            "beta" => {
                let nq = need(
                    block(&layer.beta, method)?.bearing_factor,
                    "beta.bearing_factor",
                )?;
                effective_stress::toe(overburden.at(depth)?, nq, None)
            }
            "meyerhof" => {
                let data = block(&layer.meyerhof, method)?;
                let grain = match data.ground.as_deref() {
                    Some("sand") => Grain::Sand,
                    Some("silt") => Grain::Silt,
                    _ => {
                        return Err(invalid(
                            "a toe by `meyerhof` needs its `ground`: sand or silt.",
                        ))
                    }
                };
                let above = match index.checked_sub(1).map(|i| &self.layers[i].0) {
                    Some(above) => {
                        block(&above.meyerhof, method)
                            .map_err(within("layer above".into()))?
                            .blows
                    }
                    None => 0.0,
                };
                spt::meyerhof_toe(data.blows, above, depth - top, width, grain)
            }
            "brown" => {
                let [_, factor] = need(estimate.installation, "installation")?;
                if !not_negative(factor) {
                    return Err(invalid("`installation` cannot be negative."));
                }
                Ok(factor * spt::brown_toe(block(&layer.brown, method)?.blows)?)
            }
            "eslami_fellenius" => {
                let above = need(estimate.widths_above, "widths_above")?;
                self.sounding()?
                    .eslami_fellenius_toe(depth, width, self.area_ratio()?, above)
            }
            "nottingham_schmertmann" => self.sounding()?.nottingham_schmertmann_toe(depth, width),
            _ => Err(unknown(method)),
        }
    }

    /// Strength of the ground beside a block between two depths.
    pub fn sides(&self, depths: [f64; 2]) -> EResult<Vec<Friction>> {
        let side = |slice: Slice<'_>| {
            let layer = slice.layer;
            let strength = layer.side_resistance.or(layer.undrained_strength);
            let strength = strength.ok_or_else(|| {
                within(layer_name(slice.index))(missing(
                    "a block needs `side_resistance` or `undrained_strength`.",
                ))
            })?;
            Ok(Friction {
                depths: slice.depths,
                resistance: slice.depths.map(|z| slice.at(strength, z)),
            })
        };
        self.slices(depths).into_iter().map(side).collect()
    }

    /// p-y curve at a depth inside a slice, for a pile of this width.
    pub fn lateral(
        &self,
        slice: &Slice<'_>,
        depth: f64,
        width: f64,
        overburden: &Overburden,
    ) -> EResult<PyCurve> {
        let layer = slice.layer;
        let Some(Object(data)) = &layer.p_y else {
            return Err(missing("it has no `p_y`."));
        };
        match data.kind.as_str() {
            "matlock" => {
                let strength = need(layer.undrained_strength, "undrained_strength")?;
                curves::matlock(&MatlockParams {
                    depth_m: Some(depth),
                    diameter_m: Some(width),
                    undrained_strength_pa: Some(slice.at(strength, depth)),
                    effective_vertical_stress_pa: Some(overburden.at(depth)?),
                    j: Some(need(data.j, "p_y.j")?),
                    epsilon_50: Some(need(data.epsilon_50, "p_y.epsilon_50")?),
                })
            }
            "reese" => {
                let angle = need(layer.friction_angle, "friction_angle")?;
                let factors = data.factors.as_deref().unwrap_or(&[]);
                let [a, b] = interpolate(factors, depth / width).map_err(within(
                    "`p_y.factors`, of depth over width, A, and B".into(),
                ))?;
                // The method has uniform ground: this weight gives it the stress of the layers.
                let weight = if depth > 0.0 {
                    overburden.at(depth)? / depth
                } else {
                    layer.unit_weight
                };
                curves::reese(&ReeseParams {
                    depth_m: Some(depth),
                    diameter_m: Some(width),
                    friction_angle_rad: Some(angle),
                    effective_unit_weight_n_m3: Some(weight),
                    alpha_rad: Some(angle / 2.0),
                    k0: Some(REESE_K0),
                    a: Some(a),
                    b: Some(b),
                    subgrade_modulus_n_m3: Some(need(
                        data.subgrade_modulus,
                        "p_y.subgrade_modulus",
                    )?),
                })
            }
            "points" => {
                let points = data.points.as_deref();
                let points = points.ok_or_else(|| missing("it needs `p_y.points`."))?;
                let at = |&[y, top, bottom]: &[f64; 3]| (y, slice.at([top, bottom], depth));
                py::user(points.iter().map(at).collect())
            }
            _ => Err(invalid("`p_y.kind` must be matlock, reese, or points.")),
        }
    }
}

impl Layer {
    /// Shape of its t-z curves, with a largest value of 1.
    pub fn shape(&self) -> EResult<TzCurve> {
        let Some(Object(data)) = &self.t_z else {
            return Err(missing("it has no `t_z`."));
        };
        let params = |peak: f64| ApiTzParams {
            tmax_compression_pa: Some(1.0),
            tmax_tension_pa: Some(1.0),
            zpeak_m: Some(peak),
            plateau_z_m: Some(4.0 * peak),
        };
        match data.kind.as_str() {
            "sand" => tz::api_sand(params(need(data.peak, "t_z.peak")?)),
            "clay" => {
                let residual = need(data.residual, "t_z.residual")?;
                tz::api_clay(params(need(data.peak, "t_z.peak")?), Some(residual))
            }
            "points" => {
                let points = data.points.as_deref();
                let points = points.ok_or_else(|| missing("it needs `t_z.points`."))?;
                if points.iter().any(|p| !(0.0..=1.0).contains(&p[1])) {
                    return Err(invalid(
                        "`t_z.points` has parts of the largest friction, from 0 to 1.",
                    ));
                }
                let mut points: Vec<_> = points.iter().map(|p| (p[0], p[1])).collect();
                // Without a plateau the curve would go on beyond the friction.
                points.extend(points.last().map(|&(z, t)| (2.0 * z, t)));
                tz::user(Some(points), UserTraction::Symmetric)
            }
            _ => Err(invalid("`t_z.kind` must be sand, clay, or points.")),
        }
    }

    pub fn compressibility(&self) -> EResult<Option<Compressibility>> {
        let data = self.consolidation.as_ref();
        data.map(|c| c.0.build()).transpose()
    }
}

/// Second and third columns at a value of the first, constant beyond the ends.
fn interpolate(rows: &[[f64; 3]], at: f64) -> EResult<[f64; 2]> {
    let ([first, ..], [.., last]) = (rows, rows) else {
        return Err(missing("give at least one row."));
    };
    if rows.windows(2).any(|r| r[1][0] <= r[0][0]) {
        return Err(invalid("the first column must increase."));
    }
    let pair = rows.windows(2).find(|r| at >= r[0][0] && at < r[1][0]);
    Ok(match pair {
        Some(&[[x0, a0, b0], [x1, a1, b1]]) => {
            let part = (at - x0) / (x1 - x0);
            [a0 + part * (a1 - a0), b0 + part * (b1 - b0)]
        }
        _ if at < first[0] => [first[1], first[2]],
        _ => [last[1], last[2]],
    })
}

pub(crate) fn layer_name(index: usize) -> String {
    format!("layer {}", index + 1)
}

fn unknown(method: &str) -> EngineError {
    invalid(format!(
        "method {method} is not alpha, beta, meyerhof, brown, eslami_fellenius, nottingham_schmertmann, or, on the shaft, none."
    ))
}
