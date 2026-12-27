//! `liquefaction`: profiles of soil in several earthquakes, by several correlations.
//!
//! Here are the input and its checks; [`crate::run`] assesses it. The method needs no structure.
use crate::analysis_input::Analysis;
use crate::concrete_sections::{unique, within};
use crate::extensions::{nonempty, optional};
use crate::input::{Execution, Object};
use crate::retaining_walls::{check_not_negative, check_positive, invalid, missing};
use engine_core::{EResult, EngineError};
use engine_geo::liquefaction::{
    andrus_stokoe, boulanger_idriss_cpt, boulanger_idriss_spt, youd_cpt, youd_spt, Assessment,
    Demand, Density, MagnitudeScaling, ShearWave, YoudFactors,
};
use engine_geo::{Parameter, Provenance, StratifiedProfile, StressProfile};
use serde::Deserialize;

/// Pascals in a kilopascal, the unit of the stress profile.
const KILO: f64 = 1e3;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Options {
    pub earthquakes: Vec<Object<Earthquake>>,
    pub profiles: Vec<Object<Profile>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Earthquake {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    /// Peak at the surface, over gravity.
    acceleration: f64,
    magnitude: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Profile {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub layers: Vec<Object<Layer>>,
    pub correlations: Vec<String>,
    #[serde(default, deserialize_with = "optional")]
    ground: Option<Object<Ground>>,
    #[serde(default, deserialize_with = "optional")]
    overburden_exponent: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    magnitude_scaling: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Ground {
    water_depth: f64,
    water_unit_weight: f64,
    layers: Vec<Object<Weight>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Weight {
    thickness: f64,
    unit_weight: f64,
    #[serde(default, deserialize_with = "optional")]
    saturated_unit_weight: Option<f64>,
}

/// Layer with one field measurement.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Layer {
    #[serde(deserialize_with = "nonempty")]
    pub id: String,
    pub top: f64,
    pub bottom: f64,
    #[serde(default, deserialize_with = "optional")]
    depth: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    total_stress: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    effective_stress: Option<f64>,
    /// `N60`.
    #[serde(default, deserialize_with = "optional")]
    blows: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    tip: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    sleeve: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    velocity: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    cementation: Option<f64>,
    /// Clean sand resists least.
    #[serde(default)]
    fines: f64,
    #[serde(default, deserialize_with = "optional")]
    reduction: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    overburden_exponent: Option<f64>,
    #[serde(default)]
    pub excluded: bool,
}

/// Vertical stresses of a layer.
#[derive(Clone, Copy)]
pub(crate) struct Stress {
    pub depth: f64,
    pub total: f64,
    pub effective: f64,
    pub above_water: bool,
}

impl Ground {
    /// Total and effective vertical stresses at a depth, Pa.
    pub fn vertical(&self, depth: f64) -> EResult<[f64; 2]> {
        vertical(&self.build()?, depth)
    }

    fn build(&self) -> EResult<StratifiedProfile> {
        let given = |value: f64| Some(Parameter::new(value, Provenance::Measured));
        let layer = |Object(l): &Object<Weight>| {
            engine_geo::Layer::new(
                l.thickness,
                given(l.unit_weight / KILO),
                l.saturated_unit_weight.and_then(|w| given(w / KILO)),
            )
        };
        let mut depth = 0.0;
        for (i, Object(layer)) in self.layers.iter().enumerate() {
            let place = within(format!("ground: layer {}", i + 1));
            check_positive(&[
                ("thickness", layer.thickness),
                ("unit_weight", layer.unit_weight),
                (
                    "saturated_unit_weight",
                    layer.saturated_unit_weight.unwrap_or(1.0),
                ),
            ])
            .map_err(&place)?;
            depth += layer.thickness;
            if depth > self.water_depth && layer.saturated_unit_weight.is_none() {
                return Err(place(missing(
                    "it is under water and `saturated_unit_weight` is missing.",
                )));
            }
        }
        check_not_negative(&[("ground.water_depth", self.water_depth)])?;
        check_positive(&[("ground.water_unit_weight", self.water_unit_weight)])?;
        StratifiedProfile::new(
            self.layers.iter().map(layer).collect(),
            given(self.water_depth),
            given(self.water_unit_weight / KILO),
        )
        .map_err(|d| EngineError::new(d.code, d.hint.unwrap_or(d.message)))
    }
}

fn vertical(ground: &StratifiedProfile, depth: f64) -> EResult<[f64; 2]> {
    let own = ground.stresses_at(depth).map_err(|_| {
        invalid(format!(
            "`ground` does not reach its depth, {depth} m; extend its last layer."
        ))
    })?;
    Ok([
        own.total_vertical_kpa * KILO,
        own.effective_vertical_kpa * KILO,
    ])
}

impl Profile {
    /// Vertical stresses at the depth of each layer, `None` in the excluded ones.
    pub fn stresses(&self) -> EResult<Vec<Option<Stress>>> {
        let ground = self.ground.as_ref().map(|g| g.0.build()).transpose()?;
        let water = self.ground.as_ref().map(|g| g.0.water_depth);
        let at = |Object(layer): &Object<Layer>| {
            if layer.excluded {
                return Ok(None);
            }
            let depth = layer.depth.unwrap_or(0.5 * (layer.top + layer.bottom));
            let place = within(format!("layer {}", layer.id));
            let given = [layer.total_stress, layer.effective_stress];
            let [total, effective] = match (given, &ground) {
                ([Some(total), Some(effective)], _) => [total, effective],
                (_, None) => {
                    return Err(place(missing(
                        "it needs `total_stress` and `effective_stress`, or the `ground` of its profile.",
                    )))
                }
                ([total, effective], Some(ground)) => {
                    let own = vertical(ground, depth).map_err(&place)?;
                    [total.unwrap_or(own[0]), effective.unwrap_or(own[1])]
                }
            };
            Ok(Some(Stress {
                depth,
                total,
                effective,
                above_water: water.is_some_and(|w| depth <= w),
            }))
        };
        self.layers.iter().map(at).collect()
    }

    fn scaling(&self) -> EResult<MagnitudeScaling> {
        match self.magnitude_scaling.as_deref() {
            None | Some("idriss") => Ok(MagnitudeScaling::Idriss),
            Some("andrus_stokoe") => Ok(MagnitudeScaling::AndrusStokoe),
            Some(other) => Err(invalid(format!(
                "`magnitude_scaling` {other} is not idriss or andrus_stokoe."
            ))),
        }
    }

    /// A layer in an earthquake by a correlation, and the density that its settlement takes.
    pub fn assess(
        &self,
        layer: &Layer,
        stress: Stress,
        earthquake: &Earthquake,
        correlation: &str,
    ) -> EResult<(Assessment, Density)> {
        let demand = Demand {
            depth: stress.depth,
            total_stress: stress.total,
            effective_stress: stress.effective,
            acceleration: earthquake.acceleration,
            magnitude: earthquake.magnitude,
            reduction: layer.reduction,
        };
        let need = |value: Option<f64>, name: &str| {
            value.ok_or_else(|| missing(format!("{correlation} needs `{name}`.")))
        };
        let factors = || {
            let exponent = layer.overburden_exponent.or(self.overburden_exponent);
            Ok(YoudFactors {
                magnitude: self.scaling()?,
                overburden_exponent: need(exponent, "overburden_exponent")?,
            })
        };
        let found = match correlation {
            "youd_spt" => {
                let blows = need(layer.blows, "blows")?;
                youd_spt(&demand, blows, layer.fines, &factors()?)?
            }
            "youd_cpt" => {
                let tip = need(layer.tip, "tip")?;
                youd_cpt(&demand, tip, need(layer.sleeve, "sleeve")?, &factors()?)?
            }
            "andrus_stokoe" => {
                let wave = ShearWave {
                    velocity: need(layer.velocity, "velocity")?,
                    fines: layer.fines,
                    cementation: need(layer.cementation, "cementation")?,
                };
                andrus_stokoe(&demand, &wave, self.scaling()?)?
            }
            "boulanger_idriss_spt" => {
                boulanger_idriss_spt(&demand, need(layer.blows, "blows")?, layer.fines)?
            }
            "boulanger_idriss_cpt" => {
                boulanger_idriss_cpt(&demand, need(layer.tip, "tip")?, layer.fines)?
            }
            other => {
                return Err(invalid(format!(
                    "correlation {other} is not youd_spt, youd_cpt, andrus_stokoe, boulanger_idriss_spt, or boulanger_idriss_cpt."
                )))
            }
        };
        let density = match correlation {
            "youd_cpt" | "boulanger_idriss_cpt" => Density::Cone(found.clean_sand),
            "andrus_stokoe" => Density::Velocity(found.clean_sand),
            _ => Density::Blows(found.clean_sand),
        };
        Ok((found, density))
    }

    fn check(&self, earthquakes: &[Object<Earthquake>]) -> EResult<()> {
        if self.layers.is_empty() || self.correlations.is_empty() {
            return Err(invalid("`layers` and `correlations` cannot be empty."));
        }
        unique("layer", self.layers.iter().map(|l| &l.0.id))?;
        unique("correlation", self.correlations.iter())?;
        self.scaling()?;
        let mut end = 0.0;
        for Object(layer) in &self.layers {
            let place = within(format!("layer {}", layer.id));
            check_not_negative(&[("top", layer.top)]).map_err(&place)?;
            if layer.top < end || layer.bottom <= layer.top {
                return Err(place(invalid(
                    "`top` must be below the layer above, and `bottom` below `top`; give them from the surface down.",
                )));
            }
            end = layer.bottom;
            if layer
                .depth
                .is_some_and(|z| !(layer.top..=layer.bottom).contains(&z))
            {
                return Err(place(invalid(
                    "`depth` must be between `top` and `bottom`.",
                )));
            }
        }
        let stresses = self.stresses()?;
        for (Object(layer), stress) in self.layers.iter().zip(stresses) {
            let Some(stress) = stress.filter(|s| !s.above_water) else {
                continue;
            };
            for Object(earthquake) in earthquakes {
                for correlation in &self.correlations {
                    self.assess(layer, stress, earthquake, correlation)
                        .map_err(within(format!(
                            "layer {}, earthquake {}",
                            layer.id, earthquake.id
                        )))?;
                }
            }
        }
        Ok(())
    }
}

impl Options {
    /// Rows that the results will have, for the limit on their memory.
    pub fn rows(&self) -> usize {
        let own = |p: &Profile| p.layers.len().saturating_mul(p.correlations.len());
        let rows = self.profiles.iter().map(|p| own(&p.0));
        rows.fold(0, usize::saturating_add)
            .saturating_mul(self.earthquakes.len())
    }

    fn check(&self) -> EResult<()> {
        if self.earthquakes.is_empty() || self.profiles.is_empty() {
            return Err(invalid("`earthquakes` and `profiles` cannot be empty."));
        }
        unique("earthquake", self.earthquakes.iter().map(|e| &e.0.id))?;
        unique("profile", self.profiles.iter().map(|p| &p.0.id))?;
        for Object(profile) in &self.profiles {
            profile
                .check(&self.earthquakes)
                .map_err(within(format!("profile {}", profile.id)))?;
        }
        Ok(())
    }
}

pub(crate) fn validate(e: &Execution) -> EResult<()> {
    let Some(Analysis::Liquefaction {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Ok(());
    };
    e.without_structure("liquefaction")?;
    options.check().map_err(within("liquefaction".into()))
}
