//! Data of `harmonic`: steady vibration at one frequency or many, by modes or direct.
use super::{
    check_dampers, check_members, check_nodes, check_parts, invalid, modal_damping, mode_count,
    source, Damped, Damper, PartDamping, RayleighInput,
};
use crate::analysis_input::{mass_source, CaseFactor, MassSource};
use crate::extensions::optional;
use crate::input::{Execution, Object};
use engine_analysis::dynamics::harmonic::{unbalance, HarmonicLoad};
use engine_core::EResult;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Options {
    #[serde(default, deserialize_with = "optional")]
    pub mode_count: Option<usize>,
    pub mass_kind: String,
    #[serde(default, deserialize_with = "optional")]
    pub damping: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pub mode_damping: Option<Vec<f64>>,
    #[serde(default, deserialize_with = "optional")]
    pub rayleigh: Option<Object<RayleighInput>>,
    /// Loss factor of the whole structure.
    #[serde(default)]
    pub loss_factor: f64,
    pub frequencies: Vec<f64>,
    pub loads: Vec<Object<Load>>,
    #[serde(default, deserialize_with = "optional")]
    pub direct: Option<Object<Direct>>,
    #[serde(default)]
    pub history_nodes: Vec<u32>,
    #[serde(default)]
    pub history_members: Vec<u32>,
    #[serde(default)]
    pub static_loads: Vec<Object<CaseFactor>>,
    #[serde(default, deserialize_with = "mass_source")]
    pub mass_source: Option<Object<MassSource>>,
}

/// `factor · cos(ωt + phase)` times the loads of a case, or as an acceleration of the ground.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Load {
    #[serde(default, deserialize_with = "optional")]
    case: Option<String>,
    #[serde(default, deserialize_with = "optional")]
    direction: Option<[f64; 3]>,
    #[serde(default, deserialize_with = "optional")]
    factor: Option<f64>,
    /// One factor per frequency.
    #[serde(default, deserialize_with = "optional")]
    factors: Option<Vec<f64>>,
    /// The factor is this number times ω².
    #[serde(default, deserialize_with = "optional")]
    unbalance: Option<f64>,
    #[serde(default)]
    phase: f64,
}

/// Solution of the whole matrices.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Direct {
    #[serde(default)]
    pub dampers: Vec<Object<Damper>>,
    #[serde(default)]
    pub part_damping: Vec<Object<PartDamping>>,
}

impl Options {
    pub fn loads(&self, e: &Execution) -> EResult<Vec<HarmonicLoad>> {
        let mut found = Vec::with_capacity(self.loads.len());
        for (i, Object(load)) in self.loads.iter().enumerate() {
            let place = format!("loads[{i}]");
            let count = self.frequencies.len();
            let amplitudes = match (load.factor, &load.factors, load.unbalance) {
                (Some(factor), None, None) => vec![factor; count],
                (None, Some(factors), None) if factors.len() == count => factors.clone(),
                (None, None, Some(value)) if load.case.is_some() => {
                    unbalance(value, &self.frequencies)?
                }
                _ => {
                    return Err(invalid(format!(
                        "{place}: it needs one of `factor`, `factors` with one value per frequency, and, for a case, `unbalance`."
                    )))
                }
            };
            found.push(HarmonicLoad {
                source: source(e, &place, load.case.as_ref(), load.direction)?,
                amplitudes,
                phase: load.phase,
            });
        }
        Ok(found)
    }
}

pub(super) fn validate(e: &Execution, o: &Options) -> EResult<()> {
    let none = o.frequencies.is_empty() || o.loads.is_empty();
    if none || o.frequencies.iter().any(|f| *f < 0.0) {
        return Err(invalid(
            "harmonic needs `loads` and `frequencies`, Hz, that are not negative.",
        ));
    }
    if o.loss_factor < 0.0 {
        return Err(invalid("harmonic: `loss_factor` must not be negative."));
    }
    o.loads(e)?;
    check_nodes(e, "history_nodes", &o.history_nodes)?;
    check_members(e, "history_members", &o.history_members)?;
    let Some(Object(direct)) = &o.direct else {
        mode_count(o.mode_count)?;
        // The loss factor can be all the damping.
        if o.loss_factor > 0.0 && undamped(o) {
            return Ok(());
        }
        return modal_damping(o.damping, o.mode_damping.as_ref(), o.rayleigh.as_ref()).map(|_| ());
    };
    if o.mode_count.is_some() || o.damping.is_some() || o.mode_damping.is_some() {
        return Err(invalid(
            "harmonic: `direct` has no modes; its damping is `rayleigh`, `loss_factor`, `dampers`, and `part_damping`, without `mode_count`, `damping`, or `mode_damping`.",
        ));
    }
    if let Some(Object(rayleigh)) = &o.rayleigh {
        rayleigh.build()?;
    }
    check_dampers(e, &direct.dampers)?;
    check_parts(e, &direct.part_damping, Damped::Harmonic)
}

/// Whether no viscous damping is given.
pub(crate) fn undamped(o: &Options) -> bool {
    o.damping.is_none() && o.mode_damping.is_none() && o.rayleigh.is_none()
}
