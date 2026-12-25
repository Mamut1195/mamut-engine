//! Runs `siteResponse`: every column under every record.
use super::*;
use crate::analysis_input::Analysis;
use crate::concrete_sections::within;
use crate::input::Object;
use crate::site_response::{Column, Options, Record};
use engine_geo::site_response::{Input, Response};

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
    let Some(Analysis::SiteResponse {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Err(EngineError::new("ENG-E-0012", "Inconsistent site dispatch.").into());
    };
    let mut columns = Vec::with_capacity(options.columns.len());
    for Object(column) in &options.columns {
        let place = within(format!("In column {}", column.id));
        let model = column.build(options).map_err(&place)?;
        let mut records = Vec::with_capacity(options.records.len());
        let mut largest: Option<(f64, &str)> = None;
        for Object(record) in &options.records {
            cancel.check()?;
            let motion = record.build(options).map_err(&place)?;
            match model.response(&motion.record, motion.input, &motion.iteration) {
                Ok(response) => {
                    let found = response_record(options, column, record, &response);
                    let (found, peak) = found.map_err(&place)?;
                    if largest.is_none_or(|(most, _)| peak > most) {
                        largest = Some((peak, &record.id));
                    }
                    records.push(found);
                }
                Err(error) => {
                    let text = format!(
                        "Column {} has no response to record {}; see its reason.",
                        column.id, record.id
                    );
                    push_warning(document, "API-W-GROUND-SOLUTION", text);
                    records.push(json!({"record": record.id, "reason": error.message}));
                }
            }
        }
        let mut found = json!({"column": column.id, "records": records});
        if let Some((peak, record)) = largest {
            found["largest"] = json!({"record": record, "surface_acceleration": peak});
        }
        columns.push(found);
    }
    step(cancel, progress, "siteResponse", total - 1, total)?;
    document["site_response"] = json!(columns);
    Ok(())
}

/// Record of a response, and the largest acceleration of its surface.
fn response_record(
    options: &Options,
    column: &Column,
    record: &Record,
    response: &Response,
) -> Result<(Value, f64), EngineError> {
    let mut layers = Vec::with_capacity(column.layers.len());
    for (i, (Object(layer), state)) in column.layers.iter().zip(&response.layers).enumerate() {
        layers.push(
            json!({"layer": layer.id, "strain": state.strain, "stress": state.stress,
            "modulus": state.modulus, "damping": state.damping,
            "acceleration": response.peak_acceleration(i)?}),
        );
    }
    let surface = response.peak_acceleration(0)?;
    let mut found = json!({"record": record.id, "iterations": response.iterations,
        "surface_acceleration": surface,
        "rock_acceleration": response.peak_acceleration(column.layers.len())?,
        "layers": layers});
    if !options.frequencies.is_empty() {
        let ratios = options.frequencies.iter();
        let ratios = ratios.map(|f| response.amplification(*f).map(|(size, _)| size));
        found["amplification"] = json!(ratios.collect::<Result<Vec<_>, _>>()?);
    }
    if options.histories {
        found["accelerations"] = json!(response.acceleration(0, Input::Within)?);
    }
    Ok((found, surface))
}
