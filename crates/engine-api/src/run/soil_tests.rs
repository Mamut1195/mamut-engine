//! Runs `soilTests`.
use super::*;
use crate::analysis_input::Analysis;
use crate::input::Object;
use crate::soil_tests::solve;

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
    let Some(Analysis::SoilTests {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Err(EngineError::new("ENG-E-0012", "Inconsistent soil test dispatch.").into());
    };
    let results = solve::<Failure>(options, &mut || Ok(cancel.check()?))?;
    step(cancel, progress, "soilTests", total - 1, total)?;
    document["soil_tests"] = json!(results);
    Ok(())
}
