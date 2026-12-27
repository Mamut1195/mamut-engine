//! Geotechnical data adapters; units retain their explicit prefixes.
use crate::{
    analysis_input::Analysis,
    extensions::optional,
    input::{Execution, Object},
};
use engine_geo::{
    consolidation as c, GeoResult, Layer, Parameter, Provenance, StratifiedProfile, StressProfile,
};
use serde::Deserialize;

/// Maximum consolidation1d work: sum of substeps over the entire history
/// (also split at output times) multiplied by the total number of elements.
/// Validation rejects larger values with API-E-CONSOLIDATION-WORK.
pub const MAX_CONSOLIDATION_WORK: u128 = 50_000_000;

/// Maximum dense cost: Σ intervals n³ + Σ substeps n², with n free nodes.
/// Counts all load breakpoints and outputs over the entire history, without
/// discounting reused factors. Saturating u128; API-E-CONSOLIDATION-COST.
/// Calibrated in release mode with margin below 5 s; see ENG-SFC-010, r3.
pub const MAX_CONSOLIDATION_COST: u128 = 500_000_000;
/// Maximum intervals when merging history and outputs (also limits the history
/// to 257 points). Exceeding this produces API-E-CONSOLIDATION-COST.
pub const MAX_CONSOLIDATION_SEGMENTS: u128 = 256;
/// Maximum aggregate substeps, even with a single unknown; limits the fixed
/// cost per step. Exceeding this produces API-E-CONSOLIDATION-COST.
pub const MAX_CONSOLIDATION_SUBSTEPS: u128 = 100_000;

#[derive(Deserialize)]
#[serde(try_from = "String")]
enum Origin {
    Measured,
    Assumed,
    Correlated,
    Range,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Datum {
    value: f64,
    provenance: Origin,
}
impl Datum {
    fn domain(&self) -> Parameter {
        Parameter::new(
            self.value,
            match self.provenance {
                Origin::Measured => Provenance::Measured,
                Origin::Assumed => Provenance::Assumed,
                Origin::Correlated => Provenance::Correlated,
                Origin::Range => Provenance::Range,
            },
        )
    }
}
fn parameter(value: &Option<Object<Datum>>) -> Option<Parameter> {
    value.as_ref().map(|Object(p)| p.domain())
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SoilLayer {
    thickness_m: f64,
    #[serde(default, deserialize_with = "optional")]
    gamma_kn_m3: Option<Object<Datum>>,
    #[serde(default, deserialize_with = "optional")]
    gamma_sat_kn_m3: Option<Object<Datum>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Soil {
    layers: Vec<Object<SoilLayer>>,
    #[serde(default, deserialize_with = "optional")]
    groundwater_depth_m: Option<Object<Datum>>,
    #[serde(default, deserialize_with = "optional")]
    water_unit_weight_kn_m3: Option<Object<Datum>>,
    pub depths_m: Vec<f64>,
}
impl Soil {
    pub fn profile(&self) -> GeoResult<StratifiedProfile> {
        StratifiedProfile::new(
            self.layers
                .iter()
                .map(|Object(l)| {
                    Layer::new(
                        l.thickness_m,
                        parameter(&l.gamma_kn_m3),
                        parameter(&l.gamma_sat_kn_m3),
                    )
                })
                .collect(),
            parameter(&self.groundwater_depth_m),
            parameter(&self.water_unit_weight_kn_m3),
        )
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConsolidationLayer {
    thickness_m: Object<Datum>,
    #[serde(default, deserialize_with = "optional")]
    cv_m2_s: Option<Object<Datum>>,
    #[serde(default, deserialize_with = "optional")]
    mv_per_kpa: Option<Object<Datum>>,
    #[serde(default, deserialize_with = "optional")]
    k_m_s: Option<Object<Datum>>,
    elements: usize,
    #[serde(default, deserialize_with = "optional")]
    kh_m_s: Option<Object<Datum>>,
    #[serde(default, deserialize_with = "optional")]
    secondary_ratio: Option<Object<Datum>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Layout {
    Triangle,
    Square,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Smear {
    diameter_m: f64,
    permeability_ratio: f64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Drains {
    #[serde(default, deserialize_with = "optional")]
    layout: Option<Layout>,
    #[serde(default, deserialize_with = "optional")]
    spacing_m: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    influence_m: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    diameter_m: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    band_m: Option<[f64; 2]>,
    depth_m: f64,
    #[serde(default, deserialize_with = "optional")]
    smear: Option<Object<Smear>>,
    #[serde(default, deserialize_with = "optional")]
    discharge_m3_s: Option<f64>,
}
impl Drains {
    fn domain(&self) -> GeoResult<c::VerticalDrains> {
        let influence_m = match (&self.layout, self.spacing_m, self.influence_m) {
            (Some(layout), Some(spacing), None) => match layout {
                Layout::Triangle => c::Pattern::Triangle,
                Layout::Square => c::Pattern::Square,
            }
            .influence(spacing),
            (None, None, Some(influence)) => influence,
            _ => {
                return Err(error(
                    "ENG-E-0010",
                    "`drains` needs `layout` with `spacing_m`, or `influence_m` alone.",
                ))
            }
        };
        let diameter_m = match (self.diameter_m, self.band_m) {
            (Some(diameter), None) => diameter,
            (None, Some([width, thickness])) if width > 0.0 && thickness >= 0.0 => {
                c::band_diameter(width, thickness)
            }
            (None, Some(_)) => {
                return Err(error(
                    "ENG-E-0010",
                    "`band_m` is the width and thickness of the band, positive.",
                ))
            }
            _ => {
                return Err(error(
                    "ENG-E-0010",
                    "`drains` needs one of `diameter_m` and `band_m`.",
                ))
            }
        };
        Ok(c::VerticalDrains {
            influence_m,
            diameter_m,
            depth_m: self.depth_m,
            smear: self.smear.as_ref().map(|Object(s)| c::Smear {
                diameter_m: s.diameter_m,
                permeability_ratio: s.permeability_ratio,
            }),
            discharge_m3_s: self.discharge_m3_s,
        })
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Embankment {
    half_crest_m: f64,
    slope_m: f64,
    #[serde(default)]
    offset_m: f64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Lift {
    pressure_kpa: Object<Datum>,
    placed_s: [f64; 2],
    #[serde(default, deserialize_with = "optional")]
    removed_s: Option<[f64; 2]>,
    #[serde(default, deserialize_with = "optional")]
    embankment: Option<Object<Embankment>>,
}
impl Lift {
    fn domain(&self) -> c::Lift {
        c::Lift {
            pressure_kpa: self.pressure_kpa.0.domain(),
            placed_s: self.placed_s,
            removed_s: self.removed_s,
            embankment: self.embankment.as_ref().map(|Object(e)| c::Embankment {
                half_crest_m: e.half_crest_m,
                slope_m: e.slope_m,
                offset_m: e.offset_m,
            }),
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Goal {
    #[serde(default, deserialize_with = "optional")]
    settlement_m: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    degree: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    effective_stress_kpa: Option<f64>,
}
impl Goal {
    fn domain(&self) -> GeoResult<c::Goal> {
        match (self.settlement_m, self.degree, self.effective_stress_kpa) {
            (Some(v), None, None) => Ok(c::Goal::Settlement(v)),
            (None, Some(v), None) => Ok(c::Goal::Degree(v)),
            (None, None, Some(v)) => Ok(c::Goal::EffectiveStress(v)),
            _ => Err(error(
                "ENG-E-0010",
                "Each of `goals` needs one of `settlement_m`, `degree` and `effective_stress_kpa`.",
            )),
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Secondary {
    origin_s: f64,
    primary_degree: f64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LoadPoint {
    time_s: f64,
    #[serde(default, deserialize_with = "optional")]
    delta_stress_kpa: Option<Object<Datum>>,
}
#[derive(Deserialize)]
#[serde(try_from = "String")]
enum Drainage {
    Top,
    Bottom,
    Double,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Consolidation {
    layers: Vec<Object<ConsolidationLayer>>,
    #[serde(default, deserialize_with = "optional")]
    water_unit_weight_kn_m3: Option<Object<Datum>>,
    drainage: Drainage,
    history: Vec<Object<LoadPoint>>,
    pub output_times_s: Vec<f64>,
    theta: f64,
    max_step_s: f64,
    #[serde(default, deserialize_with = "optional")]
    drains: Option<Object<Drains>>,
    #[serde(default)]
    lifts: Vec<Object<Lift>>,
    #[serde(default)]
    goals: Vec<Object<Goal>>,
    #[serde(default, deserialize_with = "optional")]
    secondary: Option<Object<Secondary>>,
}
impl Consolidation {
    pub fn profile(&self) -> GeoResult<c::ConsolidationProfile> {
        let mut profile = self.ground()?;
        let unused = |given: bool, name: &str, block: &str| {
            if given {
                return Err(error(
                    "ENG-E-0010",
                    &format!("`{name}` of a layer is only used with `{block}`; remove it or add `{block}`."),
                ));
            }
            Ok(())
        };
        match &self.drains {
            Some(Object(drains)) => {
                let kh = self.layers.iter().enumerate().map(|(i, Object(l))| {
                    parameter(&l.kh_m_s).ok_or_else(|| {
                        error(
                            "ENG-E-0003",
                            &format!(
                                "layers[{i}] needs `kh_m_s`, with its provenance, for `drains`."
                            ),
                        )
                    })
                });
                let kh = kh.collect::<GeoResult<Vec<_>>>()?;
                profile = profile.with_drains(&drains.domain()?, &kh)?;
            }
            None => unused(
                self.layers.iter().any(|Object(l)| l.kh_m_s.is_some()),
                "kh_m_s",
                "drains",
            )?,
        }
        if !self.lifts.is_empty() {
            profile =
                profile.with_lifts(self.lifts.iter().map(|Object(l)| l.domain()).collect())?;
        }
        if !self.goals.is_empty() {
            let goals = self.goals.iter().map(|Object(g)| g.domain());
            profile = profile.with_goals(goals.collect::<GeoResult<_>>()?)?;
        }
        match &self.secondary {
            Some(Object(s)) => {
                let none = Parameter::new(0.0, Provenance::Measured);
                let ratios = self.layers.iter();
                profile = profile.with_secondary(c::Secondary {
                    ratios: ratios
                        .map(|Object(l)| parameter(&l.secondary_ratio).unwrap_or(none))
                        .collect(),
                    origin_s: s.origin_s,
                    primary_degree: s.primary_degree,
                })?;
            }
            None => unused(
                self.layers
                    .iter()
                    .any(|Object(l)| l.secondary_ratio.is_some()),
                "secondary_ratio",
                "secondary",
            )?,
        }
        Ok(profile)
    }
    pub fn has_secondary(&self) -> bool {
        self.secondary.is_some()
    }
    /// Times where the load of the lifts bends.
    fn breaks(&self) -> Vec<f64> {
        let mut breaks: Vec<f64> = self
            .lifts
            .iter()
            .flat_map(|Object(l)| {
                l.placed_s
                    .into_iter()
                    .chain(l.removed_s.into_iter().flatten())
            })
            .collect();
        breaks.sort_by(f64::total_cmp);
        breaks
    }
    fn ground(&self) -> GeoResult<c::ConsolidationProfile> {
        c::ConsolidationProfile::new(
            self.layers
                .iter()
                .map(|Object(l)| c::ConsolidationLayer {
                    thickness_m: l.thickness_m.0.domain(),
                    cv_m2_s: parameter(&l.cv_m2_s),
                    mv_per_kpa: parameter(&l.mv_per_kpa),
                    k_m_s: parameter(&l.k_m_s),
                    elements: l.elements,
                })
                .collect(),
            parameter(&self.water_unit_weight_kn_m3),
            match self.drainage {
                Drainage::Top => c::Drainage::Top,
                Drainage::Bottom => c::Drainage::Bottom,
                Drainage::Double => c::Drainage::Double,
            },
        )
    }
    pub fn run_with_cancel(
        &self,
        cancelled: &mut dyn FnMut() -> bool,
    ) -> GeoResult<c::ConsolidationResult> {
        self.profile()?.solve_with_cancel(
            &self
                .history
                .iter()
                .map(|Object(p)| c::LoadPoint {
                    time_s: p.time_s,
                    delta_stress_kpa: parameter(&p.delta_stress_kpa),
                })
                .collect::<Vec<_>>(),
            &self.output_times_s,
            c::ConsolidationOptions {
                theta: self.theta,
                max_step_s: self.max_step_s,
            },
            cancelled,
        )
    }
    fn validate(&self) -> GeoResult<()> {
        self.profile()?;
        if !(0.0..=1.0).contains(&self.theta)
            || self.max_step_s <= 0.0
            || !self.max_step_s.is_finite()
            || self.history.len() < 2
            || self.output_times_s.is_empty()
        {
            return Err(error(
                "ENG-E-0010",
                "Consolidation: invalid controls, history, or outputs.",
            ));
        }
        let mut previous = -1.0;
        for (index, Object(p)) in self.history.iter().enumerate() {
            if !p.time_s.is_finite() || (index == 0 && p.time_s != 0.0) || p.time_s <= previous {
                return Err(error(
                    "ENG-E-0010",
                    "Increasing history starting at t=0 is required.",
                ));
            }
            let stress = parameter(&p.delta_stress_kpa).ok_or_else(|| {
                error("ENG-E-0003", "Missing delta_stress_kpa and its provenance.")
            })?;
            if !stress.value.is_finite() {
                return Err(error("ENG-E-0008", "Non-finite load."));
            }
            previous = p.time_s;
        }
        let end = previous;
        previous = -1.0;
        for &time in &self.output_times_s {
            if !time.is_finite() || time < 0.0 || time > end || time <= previous {
                return Err(error(
                    "ENG-E-0010",
                    "Increasing output times within the history are required.",
                ));
            }
            previous = time;
        }
        if self.breaks().last().is_some_and(|&t| t > end) {
            return Err(error(
                "ENG-E-0010",
                "A lift goes on or off after the end of the history; end the history later.",
            ));
        }
        self.validate_work()?;
        Ok(())
    }

    fn validate_work(&self) -> GeoResult<()> {
        let elements = self.layers.iter().fold(0u128, |total, Object(l)| {
            total.saturating_add(l.elements as u128)
        });
        let mut substeps = 0u128;
        let mut segments = 0u128;
        let mut outputs = self.output_times_s.iter().copied().peekable();
        let mut breaks = self.breaks().into_iter().peekable();
        for pair in self.history.windows(2) {
            let mut time = pair[0].0.time_s;
            let end = pair[1].0.time_s;
            while time < end {
                while outputs.peek().is_some_and(|&t| t <= time) {
                    outputs.next();
                }
                while breaks.peek().is_some_and(|&t| t <= time) {
                    breaks.next();
                }
                let next = breaks.peek().copied().unwrap_or(end);
                let stop = outputs.peek().copied().unwrap_or(end).min(end).min(next);
                // The conversion saturates even if the quotient becomes infinite.
                let steps = ((stop - time) / self.max_step_s).ceil().max(1.0) as u128;
                substeps = substeps.saturating_add(steps);
                segments = segments.saturating_add(1);
                if substeps.saturating_mul(elements) > MAX_CONSOLIDATION_WORK {
                    return Err(error(
                        "API-E-CONSOLIDATION-WORK",
                        "Consolidation: total work exceeds 50000000 substeps times elements; reduce the history/mesh or increase max_step_s.",
                    ));
                }
                time = stop;
            }
        }
        // The domain free_range removes one or two drains from elements+1 nodes.
        let n = elements.saturating_sub(u128::from(matches!(self.drainage, Drainage::Double)));
        let square = n.saturating_mul(n);
        let cost = segments
            .saturating_mul(square.saturating_mul(n))
            .saturating_add(substeps.saturating_mul(square));
        if cost > MAX_CONSOLIDATION_COST
            || segments > MAX_CONSOLIDATION_SEGMENTS
            || substeps > MAX_CONSOLIDATION_SUBSTEPS
        {
            return Err(error(
                "API-E-CONSOLIDATION-COST",
                "Consolidation: exceeds the dense cost of 500000000 (Σ intervals n³ + Σ substeps n², n free nodes), 256 history/output intervals, or 100000 total substeps; reduce the history/mesh/outputs or increase max_step_s.",
            ));
        }
        Ok(())
    }
}
fn error(code: &'static str, message: &str) -> engine_core::Diagnostic {
    engine_core::Diagnostic::new(code, engine_core::Severity::Error, message)
}
pub(crate) fn validate(e: &Execution) -> GeoResult<()> {
    let analysis = e.analyses.first();
    let soil = matches!(
        analysis,
        Some(Analysis::SoilProfile { .. } | Analysis::Consolidation { .. })
    );
    if soil && e.has_structure() {
        return Err(error(
            "ENG-E-0010",
            "Soil analysis requires an empty structural model, cases, and combinations.",
        ));
    }
    match analysis {
        Some(Analysis::SoilProfile { options: Object(o) }) => {
            if o.depths_m.is_empty() {
                return Err(error("ENG-E-0010", "Provide query depths."));
            }
            let profile = o.profile()?;
            for &z in &o.depths_m {
                profile.stresses_at(z)?;
            }
        }
        Some(Analysis::Consolidation { options: Object(o) }) => o.validate()?,
        _ => {}
    }
    Ok(())
}

impl TryFrom<String> for Origin {
    type Error = &'static str;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        match value.as_str() {
            "measured" => Ok(Self::Measured),
            "assumed" => Ok(Self::Assumed),
            "correlated" => Ok(Self::Correlated),
            "range" => Ok(Self::Range),
            _ => Err("Provenance: measured, assumed, correlated, or range is required."),
        }
    }
}
impl TryFrom<String> for Drainage {
    type Error = &'static str;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        match value.as_str() {
            "top" => Ok(Self::Top),
            "bottom" => Ok(Self::Bottom),
            "double" => Ok(Self::Double),
            _ => Err("Drainage: top, bottom, or double is required."),
        }
    }
}
