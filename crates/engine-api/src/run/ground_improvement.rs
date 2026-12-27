//! Runs `groundImprovement`.
use super::*;
use crate::analysis_input::Analysis;
use crate::input::Object;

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
    let Some(Analysis::GroundImprovement {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Err(
            EngineError::new("ENG-E-0012", "Inconsistent ground improvement dispatch.").into(),
        );
    };
    let found = options.solve::<Failure>(&mut || Ok(cancel.check()?))?;
    step(cancel, progress, "groundImprovement", total - 1, total)?;
    document["stone_columns"] = json!(found.stone_columns);
    document["rigid_inclusions"] = json!(found.rigid_inclusions);
    Ok(())
}
