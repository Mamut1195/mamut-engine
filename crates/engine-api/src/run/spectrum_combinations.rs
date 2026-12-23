//! `combinations` of a spectrum: static loads together with the earthquake in both senses.
use super::{case_json, input, static_state, ApiError, Failure};
use crate::analysis_input::{Analysis, Spectrum};
use crate::input::Object;
use engine_analysis::cuts::Cuts;
use engine_analysis::spectrum::{Concurrent, SeismicExtreme, SpectrumEnvelope};
use engine_analysis::static_state::StaticState;
use serde_json::{json, Value};

/// What `validate` and `run` reject before solving.
pub(super) fn validate(execution: &input::Execution) -> Result<(), Failure> {
    let Some(Analysis::Spectrum {
        options: Object(options),
    }) = execution.analyses.first()
    else {
        return Ok(());
    };
    let invalid = |message: String| Err(ApiError::InvalidInput(message).into());
    let combinations = &options.combinations;
    // Without combinations the input has already left the settlements out.
    if execution.prescribed.iter().any(|p| p.value != 0.0) {
        return invalid(
            "Spectrum combinations do not include settlements: remove them, or combine a linearStatic run with the envelopes".into(),
        );
    }
    if combinations.len() > crate::MAX_COMBINATIONS {
        let limit = crate::limits::exceeded("MAX_COMBINATIONS", crate::MAX_COMBINATIONS);
        return Err(limit.into());
    }
    for (i, Object(c)) in combinations.iter().enumerate() {
        if combinations[..i].iter().any(|earlier| earlier.0.id == c.id) {
            return invalid(format!("Spectrum combination {} is repeated", c.id));
        }
        if c.static_loads.is_empty() {
            return invalid(format!("Spectrum combination {} has no static_loads", c.id));
        }
        if c.spectrum_factor < 0.0 {
            return invalid(format!(
                "Spectrum combination {}: spectrum_factor is not negative; the earthquake acts in both senses",
                c.id
            ));
        }
        static_state::terms(execution, &c.static_loads)?;
    }
    Ok(())
}

/// The terms of each combination.
pub(super) fn terms<'a>(
    execution: &input::Execution,
    options: &'a Spectrum,
) -> Result<Vec<Vec<(&'a str, f64)>>, Failure> {
    let combinations = options.combinations.iter();
    combinations
        .map(|c| static_state::terms(execution, &c.0.static_loads))
        .collect()
}

/// `seismic_combinations` of the results. `all` is the envelope of every direction together.
pub(super) fn results(
    options: &Spectrum,
    states: &[StaticState],
    all: &SpectrumEnvelope,
    cuts: &Cuts,
) -> Result<Value, Failure> {
    let mut rows = Vec::with_capacity(states.len());
    for (Object(c), state) in options.combinations.iter().zip(states) {
        let [maximum, minimum] = all.with_static(state, c.spectrum_factor, cuts)?;
        rows.push(json!({
            "id": c.id,
            "spectrum_factor": c.spectrum_factor,
            "base_force": {"maximum": maximum.base_force, "minimum": minimum.base_force},
            "maximum": extreme(&maximum),
            "minimum": extreme(&minimum),
        }));
    }
    Ok(Value::Array(rows))
}

fn extreme(values: &SeismicExtreme) -> Value {
    let mut object = case_json(&values.results);
    add_concurrent(&mut object, &values.concurrent);
    object
}

/// Writes the forces that act together in the stations, stories, groups, and strips of a case.
pub(super) fn add_concurrent(object: &mut Value, concurrent: &Concurrent) {
    for (key, all) in [
        ("members", &concurrent.members),
        ("strips", &concurrent.strips),
    ] {
        for (i, stations) in all.iter().enumerate() {
            for (s, values) in stations.iter().enumerate() {
                object[key][i]["stations"][s]["concurrent"] = json!(values);
            }
        }
    }
    for (s, cuts) in concurrent.cuts.iter().enumerate() {
        let story = &mut object["stories"][s];
        for (i, [bottom, top]) in cuts.iter().enumerate() {
            let values = json!({"bottom": bottom, "top": top});
            match i.checked_sub(1) {
                None => story["concurrent"] = values,
                Some(group) => story["groups"][group]["concurrent"] = values,
            }
        }
    }
}
