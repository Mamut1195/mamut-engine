//! Geotechnical dispatch and serialization, without changing domain calculations.
use super::*;
use crate::{analysis_input::Analysis, input::Object};
use engine_geo::{consolidation::DerivedProperty, ParameterId, StressProfile};

pub(crate) fn budget(_: &input::Execution) -> usize {
    4
}

pub(crate) fn execute(
    e: &input::Execution,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(Progress),
    document: &mut Value,
    total: usize,
) -> Result<(), Failure> {
    cancel.check()?;
    let result = match e.analyses.first() {
        Some(Analysis::SoilProfile { options: Object(o) }) => {
            let profile = o.profile()?;
            let mut states = Vec::new();
            for &depth in &o.depths_m {
                cancel.check()?;
                let s = profile.stresses_at(depth)?;
                let paths = |all: &[ParameterId]| all.iter().map(path).collect::<Vec<_>>();
                let mut state = json!({"depth_m": s.depth_m, "total_vertical_kpa": s.total_vertical_kpa, "pore_pressure_kpa": s.pore_pressure_kpa, "effective_vertical_kpa": s.effective_vertical_kpa, "assumed_parameters": paths(&s.assumed_parameters)});
                let others = [&s.correlated_parameters, &s.range_parameters];
                origins(&mut state, others.map(|all| paths(all)));
                states.push(state);
            }
            json!({"method": "soilProfile", "states": states})
        }
        Some(Analysis::Consolidation { options: Object(o) }) => {
            let result = o
                .run_with_cancel(&mut || cancel.is_cancelled())
                .map_err(|d| {
                    if d.code == "API-I-CANCELLED" {
                        Failure::from(ApiError::Cancelled)
                    } else {
                        Failure::from(d)
                    }
                })?;
            let mut found = json!({"method": "consolidation1d", "depths_m": result.depths_m, "assumed_parameters": result.assumed_parameters,
                "states": result.states.iter().map(|s| {
                    let mut state = json!({"time_s": s.time_s, "delta_stress_kpa": s.delta_stress_kpa,
                        "excess_pore_pressure_kpa": s.excess_pore_pressure_kpa, "settlement_m": s.settlement_m, "mean_degree": s.mean_degree});
                    if !s.lift_stress_kpa.is_empty() {
                        state["lift_stress_kpa"] = json!(s.lift_stress_kpa);
                    }
                    if let Some(secondary) = s.secondary_m {
                        state["secondary_m"] = json!(secondary);
                    }
                    state
                }).collect::<Vec<_>>()});
            origins(
                &mut found,
                [result.correlated_parameters, result.range_parameters],
            );
            if !result.goals.is_empty() {
                found["goals"] = json!(result.goals);
            }
            if o.has_secondary() {
                found["primary_end_s"] = json!(result.primary_end_s);
            }
            if !result.derived.is_empty() {
                found["derived"] = result
                    .derived
                    .iter()
                    .map(|d| match d.property {
                        DerivedProperty::Cv => json!({"layer": d.layer, "cv_m2_s": d.value}),
                        DerivedProperty::Mv => json!({"layer": d.layer, "mv_per_kpa": d.value}),
                        DerivedProperty::K => json!({"layer": d.layer, "k_m_s": d.value}),
                    })
                    .collect();
            }
            found
        }
        _ => {
            return Err(
                EngineError::new("ENG-E-0012", "Inconsistent geotechnical dispatch.").into(),
            )
        }
    };
    step(cancel, progress, "geotechnical", total - 1, total)?;
    document["geotechnical"] = result;
    Ok(())
}

/// Field of the input that gave a parameter of a profile.
fn path(parameter: &ParameterId) -> String {
    match parameter {
        ParameterId::LayerGamma { layer_index } => format!("layers[{layer_index}].gamma_kn_m3"),
        ParameterId::LayerGammaSat { layer_index } => {
            format!("layers[{layer_index}].gamma_sat_kn_m3")
        }
        ParameterId::GroundwaterDepth => "groundwater_depth_m".into(),
        ParameterId::WaterUnitWeight => "water_unit_weight_kn_m3".into(),
    }
}

/// Adds the lists of the correlated parameters and of those of a range, if there are any.
fn origins(record: &mut Value, [correlated, range]: [Vec<String>; 2]) {
    for (key, list) in [
        ("correlated_parameters", correlated),
        ("range_parameters", range),
    ] {
        if !list.is_empty() {
            record[key] = json!(list);
        }
    }
}
