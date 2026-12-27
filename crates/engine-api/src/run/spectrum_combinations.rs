//! `combinations` of a spectrum: static loads together with the earthquake in both senses.
use super::{case_json, input, static_state, ApiError, Failure, Member};
use crate::analysis_input::{Analysis, Spectrum};
use crate::input::Object;
use engine_analysis::cuts::Cuts;
use engine_analysis::results::StationResult;
use engine_analysis::spectrum::{Concurrent, SeismicExtreme, SpectrumEnvelope};
use engine_analysis::static_state::StaticState;
use engine_core::MemberId;
use serde_json::{json, Value};
use std::collections::BTreeMap;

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
    let alone = &execution.model.combinations;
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
        if alone.iter().any(|other| other.id == c.id) {
            return invalid(format!(
                "{} is a combination of the loads and also one with the spectrum",
                c.id
            ));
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

/// The terms of each combination with the earthquake, and then of those of the loads alone.
pub(super) fn terms<'a>(
    execution: &'a input::Execution,
    options: &'a Spectrum,
) -> Result<Vec<Vec<(&'a str, f64)>>, Failure> {
    let combinations = options.combinations.iter();
    let mut all = combinations
        .map(|c| static_state::terms(execution, &c.0.static_loads))
        .collect::<Result<Vec<_>, _>>()?;
    for combination in &execution.model.combinations {
        let mut terms: Vec<(&str, f64)> = Vec::with_capacity(combination.terms.len());
        for term in &combination.terms {
            // A case may come twice, as in linearStatic.
            match terms.iter_mut().find(|(case, _)| *case == term.case) {
                Some((_, factor)) => *factor += term.factor,
                None => terms.push((&term.case, term.factor)),
            }
        }
        all.push(terms);
    }
    Ok(all)
}

/// `combinations` of the results: those of the loads alone, whose states are the last ones.
pub(super) fn still(
    execution: &input::Execution,
    options: &Spectrum,
    states: &[StaticState],
) -> Value {
    let states = states.iter().skip(options.combinations.len());
    let rows = execution.model.combinations.iter().zip(states);
    rows.map(|(combination, state)| {
        let mut results = case_json(state.results());
        results["case"] = json!(combination.id);
        json!({"id": combination.id, "results": results})
    })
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

/// Places of the members where the greatest moments of each combination are, between the
/// sections of `states`, together with the ones that the members already ask for.
pub(super) fn crests(
    options: &Spectrum,
    states: &[StaticState],
    all: &SpectrumEnvelope,
    members: &[Member],
    cuts: &Cuts,
) -> Result<BTreeMap<MemberId, Vec<f64>>, Failure> {
    let mut found: BTreeMap<MemberId, Vec<f64>> = BTreeMap::new();
    for (Object(c), state) in options.combinations.iter().zip(states) {
        let sides = all.with_static(state, c.spectrum_factor, cuts)?;
        for (values, sign) in sides.iter().zip([1.0, -1.0]) {
            for member in &values.results.members {
                for moment in [4, 5] {
                    if let Some(place) = crest(&member.stations, moment, sign) {
                        found.entry(member.id).or_default().push(place);
                    }
                }
            }
        }
    }
    for member in members {
        if let Some(own) = found.get_mut(&member.id) {
            own.extend(member.stations.iter().flatten());
        }
    }
    Ok(found)
}

/// Top of the parabola through the greatest value and those at its sides.
fn crest(stations: &[StationResult], field: usize, sign: f64) -> Option<f64> {
    let at = |i: usize| {
        let s: &StationResult = &stations[i];
        (s.position, sign * s.forces_local[field])
    };
    let mut top = 0;
    for i in 1..stations.len() {
        if at(i).1 > at(top).1 {
            top = i;
        }
    }
    let (x, y) = if stations.is_empty() {
        return None;
    } else {
        at(top)
    };
    // Two sections share the place of a load.
    let left = (0..top).rev().map(at).find(|(p, _)| x - p > 1e-9)?;
    let right = (top..stations.len()).map(at).find(|(p, _)| p - x > 1e-9)?;
    let [a, b] = [left, right].map(|(p, v)| (p - x, (v - y) / (p - x)));
    let curvature = (b.1 - a.1) / (b.0 - a.0);
    let slope = a.1 - curvature * a.0;
    let place = x - slope / (2.0 * curvature);
    let inside = curvature < 0.0 && place > left.0 && place < right.0;
    (inside && (place - x).abs() > 1e-9).then_some(place)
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
