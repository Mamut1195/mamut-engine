//! Runs `liquefaction`: every layer of each profile, in every earthquake and by every correlation.
use super::*;
use crate::analysis_input::Analysis;
use crate::concrete_sections::within;
use crate::input::Object;
use crate::liquefaction::{Earthquake, Profile, Stress};
use engine_geo::liquefaction::{
    potential_index, reconsolidation, PotentialLayer, Resistance, SandLayer,
};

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
    let Some(Analysis::Liquefaction {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Err(EngineError::new("ENG-E-0012", "Inconsistent liquefaction dispatch.").into());
    };
    let mut profiles = Vec::with_capacity(options.profiles.len());
    for Object(profile) in &options.profiles {
        let place = within(format!("In profile {}", profile.id));
        let stresses = profile.stresses().map_err(&place)?;
        let mut results = Vec::new();
        for Object(earthquake) in &options.earthquakes {
            for correlation in &profile.correlations {
                cancel.check()?;
                let found = assess(profile, &stresses, earthquake, correlation);
                results.push(found.map_err(&place)?);
            }
        }
        let lowest: Vec<_> = profile
            .correlations
            .iter()
            .filter_map(|correlation| lowest(&results, correlation))
            .collect();
        profiles.push(json!({"profile": profile.id, "results": results, "lowest": lowest}));
    }
    step(cancel, progress, "liquefaction", total - 1, total)?;
    document["liquefaction"] = json!(profiles);
    Ok(())
}

fn assess(
    profile: &Profile,
    stresses: &[Option<Stress>],
    earthquake: &Earthquake,
    correlation: &str,
) -> Result<Value, EngineError> {
    let mut records = Vec::with_capacity(stresses.len());
    let (mut index, mut sands, mut places) = (Vec::new(), Vec::new(), Vec::new());
    for (i, (Object(layer), stress)) in profile.layers.iter().zip(stresses).enumerate() {
        let mut record = json!({"layer": layer.id, "state": "excluded"});
        let Some(stress) = stress else {
            records.push(record);
            continue;
        };
        record["depth"] = json!(stress.depth);
        record["total_stress"] = json!(stress.total);
        record["effective_stress"] = json!(stress.effective);
        if stress.above_water {
            record["state"] = json!("above_water");
            records.push(record);
            continue;
        }
        let (found, density) = profile.assess(layer, *stress, earthquake, correlation)?;
        record["state"] = json!(match found.resistance {
            Resistance::Ratio(_) => "sand",
            Resistance::Dense => "too_dense",
            Resistance::Clay => "clay",
        });
        for (key, value) in [
            ("reduction", found.reduction),
            ("stress_ratio", found.stress_ratio),
            ("normalized", found.normalized),
            ("clean_sand", found.clean_sand),
            ("magnitude_factor", found.magnitude_factor),
            ("overburden_factor", found.overburden_factor),
        ] {
            record[key] = json!(value);
        }
        let factor = found.factor();
        if let (Resistance::Ratio(resistance), Some(factor)) = (found.resistance, factor) {
            record["resistance"] = json!(resistance);
            record["factor"] = json!(factor);
        }
        index.push(PotentialLayer {
            top: layer.top,
            bottom: layer.bottom,
            factor,
        });
        sands.push(SandLayer {
            thickness: layer.bottom - layer.top,
            density,
            factor,
        });
        places.push(i);
        records.push(record);
    }
    let settled = reconsolidation(&sands)?;
    for (i, strain) in places.into_iter().zip(&settled.strains) {
        if let Some(shear) = strain.shear {
            records[i]["shear_strain"] = json!(shear);
        }
        records[i]["volume_strain"] = json!(strain.volume);
    }
    Ok(
        json!({"earthquake": earthquake.id, "correlation": correlation, "layers": records,
        "potential_index": potential_index(&index)?, "settlement": settled.total}),
    )
}

/// Lowest factor of a correlation among the earthquakes and layers.
fn lowest(results: &[Value], correlation: &str) -> Option<Value> {
    let mut least: Option<(f64, Value)> = None;
    for result in results.iter().filter(|r| r["correlation"] == correlation) {
        for layer in result["layers"].as_array().into_iter().flatten() {
            if let Some(factor) = layer["factor"].as_f64() {
                if least.as_ref().is_none_or(|(f, _)| factor < *f) {
                    least = Some((
                        factor,
                        json!({"correlation": correlation, "earthquake": result["earthquake"],
                            "layer": layer["layer"], "factor": factor}),
                    ));
                }
            }
        }
    }
    least.map(|(_, record)| record)
}
