//! Runs `footings`: gives its forces as reactions to the same checks as `foundations` and the
//! footings of `concrete_design`.
use super::*;
use crate::analysis_input::Analysis;
use crate::footings::{Case, Options};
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
    let Some(Analysis::Footings {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Err(EngineError::new("ENG-E-0012", "Inconsistent footing dispatch.").into());
    };
    let mut found = given(options);
    let inner = &options.inner;
    if let Some(foundations) = &inner.foundations {
        super::foundations::execute(inner, foundations, cancel, &mut found)?;
    }
    if let Some(design) = &inner.concrete_design {
        concrete_members::execute(inner, design, cancel, &mut found)?;
    }
    step(cancel, progress, "footings", total - 1, total)?;
    if let (Some(all), Some(own)) = (
        document["diagnostics"].as_array_mut(),
        found["diagnostics"].as_array_mut(),
    ) {
        all.append(own);
    }
    for name in [
        "footings",
        "concrete_footings",
        "concrete_sections",
        "concrete_straps",
        "piles",
        "pile_groups",
    ] {
        if let Some(part) = found.get_mut(name) {
            document[name] = part.take();
        }
    }
    Ok(())
}

/// Document with the reactions that hold the forces. Those that swing are the extremes of a
/// seismic combination, whose components do not act together.
fn given(options: &Options) -> Value {
    let nodes = |case: &Case, side: f64| {
        let nodes = case.forces.iter().map(|Object(f)| {
            let [center, swing] = f.reactions();
            let mut row = center;
            for (value, swing) in row.iter_mut().zip(swing) {
                *value += side * swing;
            }
            json!({"id": f.node, "reactions": row})
        });
        json!({"nodes": nodes.collect::<Vec<_>>()})
    };
    let mut document = empty_document();
    document["methods"] = json!(["linearStatic"]);
    let (mut together, mut apart) = (Vec::new(), Vec::new());
    for Object(case) in &options.cases {
        if case.swings() {
            apart.push(json!({"id": case.id, "maximum": nodes(case, 1.0),
                "minimum": nodes(case, -1.0)}));
        } else {
            let mut own = nodes(case, 0.0);
            own["case"] = json!(case.id);
            together.push(own);
        }
    }
    document["cases"] = json!(together);
    document["seismic_combinations"] = json!(apart);
    document
}
