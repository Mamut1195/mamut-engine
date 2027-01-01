//! Registered adapters for static analysis and its linear postprocessing.
use super::*;
use engine_analysis::combination::{combine_with_check, Settlements};
use engine_contracts::MemberLoad;

pub(crate) fn budget(execution: &input::Execution) -> usize {
    execution.model.cases.len() + execution.struts.len() + 5
}

pub(crate) fn execute(context: MethodContext<'_>) -> Result<(), Failure> {
    let MethodContext {
        execution,
        members,
        shells,
        cuts,
        seismic,
        contributions,
        system,
        cancel,
        progress,
        document,
        total,
        modal,
        ..
    } = context;
    let model = &execution.model;
    if model.cases.is_empty() {
        return Err(
            ApiError::InvalidInput("linearStatic requires at least one case".into()).into(),
        );
    }
    let mut cases = Vec::new();
    let mut solutions = Vec::new();
    let requested: Vec<_> = model
        .cases
        .iter()
        .map(|case| (CaseRef(case.name.clone()), 1.0))
        .collect();
    // One factorization serves every load case.
    let solved = StaticLinear::run_about_with_check(system, &requested, [0.0; 3], &mut || {
        check_cancel(cancel)
    });
    cancel.check()?;
    for (index, solution) in solved?.cases.into_iter().enumerate() {
        cancel.check()?;
        system.settle(&requested[index..=index])?;
        let heated = super::temperature::recovery_bars(members, index)?;
        let views = member_views(members, &heated, index, None);
        let surfaces = crate::shells::views(shells, index);
        let recovered = CaseResults::recover_with_surfaces(
            &solution,
            system,
            &views,
            &surfaces,
            cuts,
            &mut || check_cancel(cancel),
        );
        cancel.check()?;
        cases.push(recovered?);
        solutions.push(solution);
        step(cancel, progress, "case", index + 4, total)?;
    }
    if !model.combinations.is_empty() {
        let stations: Vec<Vec<f64>> = members
            .iter()
            .map(|member| {
                let mut positions: Vec<_> = cases
                    .iter()
                    .flat_map(|case| {
                        case.members
                            .iter()
                            .filter(|m| m.id == member.id)
                            .flat_map(|m| m.stations.iter().map(|s| s.position))
                    })
                    .collect();
                positions.sort_by(f64::total_cmp);
                positions.dedup();
                positions
            })
            .collect();
        for (index, solution) in solutions.iter().enumerate() {
            cancel.check()?;
            system.settle(&requested[index..=index])?;
            let heated = super::temperature::recovery_bars(members, index)?;
            let views = member_views(members, &heated, index, Some(&stations));
            let surfaces = crate::shells::views(shells, index);
            let recovered = CaseResults::recover_with_surfaces(
                solution,
                system,
                &views,
                &surfaces,
                cuts,
                &mut || check_cancel(cancel),
            );
            cancel.check()?;
            cases[index] = recovered?;
        }
    }
    if let Some(even) = crate::load_envelopes::places(execution) {
        let jumps = crate::load_envelopes::jumps(execution);
        let own = |m: &Member| {
            let sides = jumps.get(&m.id).map_or(&[][..], Vec::as_slice);
            crate::load_envelopes::merged(even.clone(), sides)
        };
        let places: Vec<_> = members.iter().map(own).collect();
        let mut rows = Vec::with_capacity(solutions.len());
        for (index, solution) in solutions.iter().enumerate() {
            let heated = super::temperature::recovery_bars(members, index)?;
            let views = member_views(members, &heated, index, None);
            let (map, global) = (system.dof_map(), &solution.global_displacements);
            let read = |(view, places): (_, &Vec<f64>)| {
                engine_analysis::results::recover_at(view, map, global, places)
            };
            let each = views.iter().zip(&places).map(read);
            rows.push(each.collect::<Result<Vec<_>, _>>()?);
            cancel.check()?;
        }
        super::load_envelopes::curves(execution, &places, &rows, cancel, document)?;
    }
    system.settle(&[])?;
    let mut found = Value::Array(cases.iter().map(case_json).collect());
    super::seismic::add_stiffness(&mut found, &cuts.stories, &cases, seismic);
    document["cases"] = found;
    if !model.combinations.is_empty() {
        let method = crate::methods::resolve(
            "combinations",
            crate::methods::RESULTS_CONTRACT,
            execution.allow_experimental,
        )?;
        method.run(MethodContext {
            execution,
            members,
            shells,
            cuts,
            seismic,
            contributions,
            system,
            cancel,
            progress,
            document,
            total,
            cases: &cases,
            modal,
        })?;
    } else {
        step(cancel, progress, "combinations", total - 1, total)?;
    }
    Ok(())
}

pub(crate) fn combinations(context: MethodContext<'_>) -> Result<(), Failure> {
    let MethodContext {
        execution,
        members,
        system,
        cancel,
        progress,
        document,
        total,
        cases,
        ..
    } = context;
    let model = &execution.model;
    if cases.len() != model.cases.len() {
        return Err(ApiError::InvalidInput(
            "combinations requires results from all linear cases".into(),
        )
        .into());
    }
    let mut combinations = Vec::new();
    let settlements = if system.has_settlements() {
        Settlements::OfEachCase
    } else {
        Settlements::OfTheSystem
    };
    for combination in &model.combinations {
        cancel.check()?;
        let combined = combine_with_check(combination, cases, settlements, &mut || {
            check_cancel(cancel)
        });
        cancel.check()?;
        let mut combined = combined?;
        let loads = combined_loads(execution, members, combination)?;
        let views: Vec<_> = members
            .iter()
            .zip(&loads)
            .map(|(member, loads)| MemberRecovery {
                id: member.id,
                nodes: &member.nodes,
                element: member.element.as_ref(),
                dim: member.dim,
                params: &member.params,
                committed: &[],
                loads,
                stations: None,
            })
            .collect();
        let added = engine_analysis::results::add_critical_stations(
            &mut combined.results,
            system.dof_map(),
            &views,
            &mut || check_cancel(cancel),
        );
        cancel.check()?;
        added?;
        let settled = combined.results.nodes.iter().any(|n| {
            let mut prescribed = n.prescribed_displacements.iter().flatten();
            prescribed.any(|v| *v != 0.0)
        });
        if settled && settlements == Settlements::OfTheSystem {
            let mut warning = diagnostic("API-W-COMBINED-PRESCRIBED", "warning", format!("#85: combination {}: prescribed displacements = sum of factor·δ; a single settlement is weighted by its factor. Repeated settlements are rejected.", combination.id));
            warning
                .entities
                .push(json!({"kind": "case", "id": combination.id}));
            push_diagnostic(document, warning);
        }
        combinations.push(json!({"id": combined.id, "results": case_json(&combined.results)}));
    }
    document["combinations"] = json!(combinations);
    step(cancel, progress, "combinations", total - 1, total)
}

/// Span loads of every member under a combination, multiplied by its factors.
fn combined_loads(
    execution: &input::Execution,
    members: &[Member],
    combination: &engine_model::Combination,
) -> Result<Vec<Vec<MemberLoad>>, Failure> {
    let mut out = vec![Vec::new(); members.len()];
    for term in &combination.terms {
        let cases = &execution.model.cases;
        let Some(case) = cases.iter().position(|case| case.name == term.case) else {
            continue;
        };
        for (loads, member) in out.iter_mut().zip(members) {
            for load in &member.loads[case] {
                loads.push(load.scaled(term.factor)?);
            }
        }
    }
    Ok(out)
}

fn member_views<'a>(
    members: &'a [Member],
    heated: &'a [Option<engine_elements_truss::LinearTruss>],
    index: usize,
    stations: Option<&'a [Vec<f64>]>,
) -> Vec<MemberRecovery<'a>> {
    members
        .iter()
        .zip(heated)
        .enumerate()
        .map(|(ordinal, (member, bar))| {
            let element: &dyn Element = match bar {
                Some(bar) => bar,
                None => member.element.as_ref(),
            };
            MemberRecovery {
                id: member.id,
                nodes: &member.nodes,
                element,
                dim: member.dim,
                params: &member.params,
                committed: &[],
                loads: &member.loads[index],
                stations: match stations {
                    Some(all) => Some(all[ordinal].as_slice()),
                    None => member.stations.as_deref(),
                },
            }
        })
        .collect()
}

fn check_cancel(cancel: &CancelToken) -> engine_core::EResult<()> {
    cancel
        .check()
        .map_err(|_| EngineError::new("ENG-E-0012", "Cancellation requested by the facade"))
}
