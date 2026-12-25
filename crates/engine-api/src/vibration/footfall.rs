//! Data of `footfall`: vibration of floors, footbridges, and stairs by people.
use super::{check_case, check_nodes, invalid, modal_damping, mode_count, RayleighInput};
use crate::analysis_input::{mass_source, CaseFactor, MassSource};
use crate::extensions::optional;
use crate::input::{Execution, Object};
use engine_analysis::dynamics::random::FrequencyTable;
use engine_core::EResult;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Options {
    pub mode_count: usize,
    pub mass_kind: String,
    #[serde(default, deserialize_with = "optional")]
    pub damping: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    pub mode_damping: Option<Vec<f64>>,
    #[serde(default, deserialize_with = "optional")]
    pub rayleigh: Option<Object<RayleighInput>>,
    /// Weight of the person or group, where they walk.
    pub weight: Object<CaseFactor>,
    pub harmonics: Vec<Object<Harmonic>>,
    /// Steps per second.
    pub paces: Vec<f64>,
    #[serde(default, deserialize_with = "optional")]
    pub walk: Option<Object<WalkInput>>,
    #[serde(default, deserialize_with = "optional")]
    pub impulse: Option<Object<Impulse>>,
    pub history_nodes: Vec<u32>,
    #[serde(default, deserialize_with = "mass_source")]
    pub mass_source: Option<Object<MassSource>>,
}

/// Part of the force of a step.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Harmonic {
    pub multiple: f64,
    pub coefficient: f64,
    #[serde(default)]
    pub phase: f64,
}

/// Vibration from rest.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WalkInput {
    pub duration: f64,
    pub window: f64,
}

/// One step as a blow.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Impulse {
    /// `[natural frequency, impulse]`.
    impulses: Vec<[f64; 2]>,
    pub duration: f64,
}

impl Impulse {
    pub fn table(&self) -> EResult<FrequencyTable> {
        FrequencyTable::new(self.impulses.clone()).map_err(|mut error| {
            error.message = format!("footfall impulse: {}", error.message);
            error
        })
    }
}

pub(super) fn validate(e: &Execution, o: &Options) -> EResult<()> {
    mode_count(Some(o.mode_count))?;
    modal_damping(o.damping, o.mode_damping.as_ref(), o.rayleigh.as_ref())?;
    check_case(e, "weight", &o.weight.0.case)?;
    check_nodes(e, "history_nodes", &o.history_nodes)?;
    if o.history_nodes.is_empty() || o.paces.is_empty() || o.paces.iter().any(|p| *p <= 0.0) {
        return Err(invalid(
            "footfall needs `history_nodes`, where the vibration is read, and positive `paces`, steps per second.",
        ));
    }
    if o.harmonics.is_empty() || o.harmonics.iter().any(|h| h.0.multiple <= 0.0) {
        return Err(invalid(
            "footfall needs `harmonics` with a positive `multiple`: 1 is one cycle per step.",
        ));
    }
    if let Some(Object(walk)) = &o.walk {
        if walk.window <= 0.0 || walk.duration < walk.window {
            return Err(invalid(
                "walk: `duration` is at least `window`, the time of the running RMS, which is positive.",
            ));
        }
    }
    if let Some(Object(impulse)) = &o.impulse {
        impulse.table()?;
        if impulse.duration <= 0.0 {
            return Err(invalid(
                "impulse: `duration`, the time between steps, must be positive.",
            ));
        }
    }
    Ok(())
}
