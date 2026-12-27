//! Runs `recordSpectrum`: each record with every damping ratio.
use super::*;
use crate::analysis_input::Analysis;
use crate::concrete_sections::within;
use crate::input::Object;
use engine_analysis::dynamics::response_spectrum::response_spectrum;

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
    let Some(Analysis::RecordSpectrum {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Err(EngineError::new("ENG-E-0012", "Inconsistent record dispatch.").into());
    };
    let mut spectra = Vec::with_capacity(options.records.len() * options.damping.len());
    for Object(record) in &options.records {
        let accelerations = record.scaled();
        for &damping in &options.damping {
            let mut points = Vec::with_capacity(options.periods.len());
            for period in &options.periods {
                cancel.check()?;
                let period = std::slice::from_ref(period);
                let found = response_spectrum(&accelerations, record.time_step, period, damping);
                for p in found.map_err(within(format!("In record {}", record.id)))? {
                    points.push(json!({"period": p.period, "displacement": p.displacement,
                        "velocity": p.velocity, "acceleration": p.acceleration,
                        "pseudo_acceleration": p.pseudo_acceleration}));
                }
            }
            spectra.push(json!({"record": record.id, "damping": damping, "points": points}));
        }
    }
    step(cancel, progress, "recordSpectrum", total - 1, total)?;
    document["record_spectra"] = json!(spectra);
    Ok(())
}
