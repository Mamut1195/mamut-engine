//! `pDeltaCombinations`: second order of every load combination, each one on its own.
use super::advanced::{bounded_steps, check_cancel, geometric_producers, second_order_results};
use super::*;
use engine_analysis::pdelta::PDeltaOutcome;
use engine_analysis::pdelta_combination::{CombinationOptions, PDeltaCombinations};

pub(crate) fn budget(execution: &input::Execution) -> usize {
    execution.model.combinations.len() + 4
}

/// What `validate` and `run` reject before solving.
pub(crate) fn gate(
    execution: &input::Execution,
    options: &crate::analysis_input::PDeltaCombinations,
) -> Result<(), Failure> {
    if execution.model.combinations.is_empty() {
        return Err(ApiError::InvalidInput(
            "pDeltaCombinations requires at least one load combination".into(),
        )
        .into());
    }
    bounded_steps(options.max_iterations)
}

pub(crate) fn execute(context: MethodContext<'_>) -> Result<(), Failure> {
    let MethodContext {
        execution,
        members,
        shells,
        cuts,
        contributions,
        system,
        cancel,
        progress,
        document,
        total,
        ..
    } = context;
    let Analysis::PDeltaCombinations {
        options: input::Object(o),
    } = &execution.analyses[0]
    else {
        return Err(ApiError::InvalidInput("Inconsistent analysis adapter".into()).into());
    };
    gate(execution, o)?;
    let options = CombinationOptions {
        tolerance: o.tolerance,
        max_iterations: o.max_iterations,
    };
    let solver = PDeltaCombinations::new(system, options, &mut || check_cancel(cancel));
    cancel.check()?;
    let solver = solver?;
    let mut report = Vec::new();
    let mut results = Vec::new();
    let mut failed = Vec::new();
    let mut status = Status::Ok;
    let mut two_by_two = false;
    for (index, combination) in execution.model.combinations.iter().enumerate() {
        let terms: Vec<_> = combination
            .terms
            .iter()
            .map(|t| (t.case.as_str(), t.factor))
            .collect();
        system.set_geometric_producers(geometric_producers(
            members,
            shells,
            contributions,
            system,
            execution,
            &terms,
            cancel,
        )?)?;
        let solved = solver.solve(
            system,
            CaseRef(combination.id.clone()),
            terms
                .iter()
                .map(|(case, factor)| (CaseRef((*case).into()), *factor))
                .collect(),
            &mut || check_cancel(cancel),
        );
        cancel.check()?;
        let solved = solved.map_err(|mut error| {
            error.entities.push(EntityRef::Case(combination.id.clone()));
            error
        })?;
        two_by_two |= solved.inertia_uses_2x2 != Some(false);
        let id = &combination.id;
        let (outcome, code, cause) = match solved.outcome {
            PDeltaOutcome::Completed => (Status::Ok, "", String::new()),
            PDeltaOutcome::NotConverged => (
                Status::NotConverged,
                "ENG-E-0007",
                format!("P-Delta: combination {id} does not converge in {} iterations; it may be close to buckling", o.max_iterations),
            ),
            PDeltaOutcome::Unstable { negative_eigenvalues } => (
                Status::Unstable,
                "ENG-E-0006",
                format!("P-Delta: combination {id} buckles the structure: K + Kg has {negative_eigenvalues} negative eigenvalues"),
            ),
        };
        report.push(
            json!({"id": id, "status": outcome, "iterations": solved.iterations,
            "correction": solved.correction,
            "inertia": [solved.inertia.0, solved.inertia.1, solved.inertia.2]}),
        );
        if outcome != Status::Ok {
            let mut found = diagnostic(code, "error", cause);
            found.entities.push(json!({"kind": "case", "id": id}));
            failed.push(found);
            // An unstable combination says more than a slow one.
            if status != Status::Unstable {
                status = outcome;
            }
        }
        // A failure discards every result, but the other combinations still get checked.
        if let (Status::Ok, Some(state)) = (status, solved.state()) {
            let found = second_order_results(
                &state,
                &terms,
                system,
                members,
                (shells, cuts),
                execution,
                cancel,
            )?;
            results.push(json!({"id": id, "results": case_json(&found)}));
        }
        step(cancel, progress, "combinations", index + 4, total)?;
    }
    system.settle(&[])?;
    if two_by_two {
        push_warning(document, "API-W-PDELTA-INERTIA", "#78: 2×2 inertia uses copysign without a confirmed test (or backend has no metadata); review stability.".into());
    }
    document["convergence"] = json!({"method": execution.methods[0], "status": status,
        "tolerance": o.tolerance, "max_iterations": o.max_iterations, "combinations": report});
    if status != Status::Ok {
        return Err(Failure(status, failed));
    }
    document["combinations"] = json!(results);
    Ok(())
}
