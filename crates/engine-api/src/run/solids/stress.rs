//! Stages and strength reductions of `solids`.
use super::fields::Solved;
use super::*;
use crate::run::advanced::check_cancel;
use crate::solids::stress::{Hold, Plan, Stress};
use engine_elements_solid::{
    principal_stresses, Advance, SolidLoads, SolidProblem, SolidState, Voigt,
};
use std::collections::BTreeMap;

pub(super) fn run(
    options: &Options,
    body: &Body,
    solved: &Solved,
    cancel: &CancelToken,
    document: &mut Value,
    found: &mut Value,
) -> Result<(), Failure> {
    let Some(Object(stress)) = &options.stress else {
        return Ok(());
    };
    cancel.check()?;
    let plans = stress.plans(body, options)?;
    let loads: Vec<SolidLoads> = plans.iter().map(|p| with_fields(p, solved)).collect();
    let problem = problem(stress, body)?;
    let mut check = || check_cancel(cancel);
    // None for a stage that did not reach its whole load.
    let mut states: Vec<Option<SolidState>> = Vec::with_capacity(plans.len());
    let mut stages = Vec::with_capacity(plans.len());
    for (i, plan) in plans.iter().enumerate() {
        let id = &stress.stages[i].0.id;
        let from = match plan.after.map(|k| (k, &states[k])) {
            None => problem.initial_state(),
            Some((_, Some(state))) => state.clone(),
            Some((k, None)) => {
                let before = &stress.stages[k].0.id;
                stages.push(json!({"stage": id, "reached": 0.0, "reason":
                    format!("Stage {before}, from which it goes on, did not reach its whole load.")}));
                states.push(None);
                continue;
            }
        };
        let done = problem.advance_with_check(&from, &loads[i], &plan.settings, &mut check);
        let done = done.map_err(within(format!("In stage {id}")));
        let done = stopped(done, cancel)?;
        if !done.is_complete() {
            let text = format!(
                "Stage {id} stops at {:.1} % of its change of load: its results are those of that load.",
                100.0 * done.reached
            );
            push_warning(document, "API-W-STAGE-STOPPED", text);
        }
        let mut result = stage(&done, &problem, body, &stress.supports)?;
        result["stage"] = json!(id);
        if stress.points {
            result["points"] = points(&problem, &done.state, body.dim());
        }
        stages.push(result);
        states.push(done.is_complete().then_some(done.state));
    }
    found["stages"] = json!(stages);

    let mut reductions = Vec::with_capacity(stress.strength_reductions.len());
    for Object(reduction) in &stress.strength_reductions {
        let k = reduction.stage(stress)?;
        let settings = reduction.settings()?;
        let done = problem.strength_reduction_with_check(&loads[k], &settings, &mut check);
        let done = done.map_err(within(format!(
            "In the strength reduction of {}",
            reduction.stage
        )));
        let done = stopped(done, cancel)?;
        let trials = done.trials.iter().map(|t| {
            json!({"factor": t.factor, "reached": t.reached,
                "largest_displacement": t.largest_displacement})
        });
        let mut result = json!({"stage": reduction.stage, "factor": done.factor,
            "trials": trials.collect::<Vec<_>>(),
            "displacements": by_node(&done.state.displacements, body.dim()),
            "plastic_strains": plastic_strains(&done.state)});
        if let Some(collapse) = done.collapse {
            result["collapse"] = json!(collapse);
        }
        reductions.push(result);
    }
    if !reductions.is_empty() {
        found["strength_reductions"] = json!(reductions);
    }
    Ok(())
}

pub(super) fn problem(stress: &Stress, body: &Body) -> Result<SolidProblem, Failure> {
    Ok(SolidProblem::new(
        body.mesh.clone(),
        &stress.materials(body)?,
        &stress.supports(body)?,
    )?)
}

/// The loads of a stage with what the flows and the heat runs gave.
pub(super) fn with_fields(plan: &Plan, solved: &Solved) -> SolidLoads {
    let mut loads = plan.loads.clone();
    if let Some(flow) = plan.flow {
        loads.pore_pressure = Some(solved.pore_pressures[flow].clone());
    }
    if let Some(heat) = &plan.heat {
        let temperatures = &solved.temperatures[heat.run][heat.interval];
        let change = temperatures.iter().map(|t| t - heat.reference);
        loads.temperature = Some(change.collect());
    }
    loads
}

fn by_node(values: &[f64], dim: usize) -> Vec<&[f64]> {
    values.chunks_exact(dim).collect()
}

/// The components that can differ from zero.
fn components(stress: &Voigt, dim: usize) -> Value {
    plane(*stress, if dim == 2 { 4 } else { 6 })
}

/// Largest accumulated plastic strain of each cell.
fn plastic_strains(state: &SolidState) -> Vec<f64> {
    let cells = state.points.iter();
    let largest = cells.map(|p| p.iter().fold(0.0, |m: f64, p| m.max(p.plastic_strain)));
    largest.collect()
}

fn stage(
    done: &Advance,
    problem: &SolidProblem,
    body: &Body,
    supports: &[Object<Hold>],
) -> Result<Value, Failure> {
    let (state, dim) = (&done.state, body.dim());
    let mut reactions = Vec::with_capacity(supports.len());
    for Object(hold) in supports {
        let mut force = vec![0.0; dim];
        for axis in hold.axes(dim)? {
            let nodes = body.nodes(&hold.place)?.iter();
            force[axis] = nodes.map(|n| state.reactions[n * dim + axis]).sum();
        }
        reactions.push(json!({"place": hold.place, "force": force}));
    }
    let mut total = vec![0.0; dim];
    for node in state.reactions.chunks_exact(dim) {
        total.iter_mut().zip(node).for_each(|(t, r)| *t += r);
    }

    let smooth = problem.smooth(state);
    // Every cell of a material has the same stress at a node.
    let mut nodal: Vec<BTreeMap<usize, Voigt>> = vec![BTreeMap::new(); body.materials.len()];
    for (cell, stresses) in body.mesh.cells().iter().zip(&smooth.nodal) {
        nodal[cell.material].extend(cell.nodes.iter().copied().zip(stresses.iter().copied()));
    }
    let extreme = |largest: bool| {
        let all = nodal.iter().zip(&body.materials);
        let all = all.flat_map(|(nodes, m)| nodes.iter().map(move |(n, s)| (m, n, s)));
        let mut most: Option<(f64, &String, &usize)> = None;
        for (material, node, stress) in all {
            let principal = principal_stresses(stress);
            let own = if largest { principal[0] } else { -principal[2] };
            if most.is_none_or(|(size, ..)| own > size) {
                most = Some((own, material, node));
            }
        }
        most.filter(|(size, ..)| *size > 0.0).map(
            |(size, material, node)| json!({"stress": size, "node": node, "material": material}),
        )
    };
    let (tension, compression) = (extreme(true), extreme(false));
    let stresses = nodal.iter().zip(&body.materials).map(|(nodes, material)| {
        let values: Vec<Value> = nodes.values().map(|s| components(s, dim)).collect();
        let principal: Vec<_> = nodes.values().map(principal_stresses).collect();
        json!({"material": material, "nodes": nodes.keys().collect::<Vec<_>>(),
            "stresses": values, "principal": principal})
    });
    let energies = smooth.error_energy.iter().copied().enumerate();
    let worst = energies.fold((0, 0.0), |a, b| if b.1 > a.1 { b } else { a });
    let mut result = json!({"reached": done.reached,
        "displacements": by_node(&state.displacements, dim),
        "reactions": reactions, "total_reaction": total,
        "stresses": stresses.collect::<Vec<_>>(),
        "stress_error": smooth.relative_error, "worst_cell": worst.0});
    if let Some(tension) = tension {
        result["largest_tension"] = tension;
    }
    if let Some(compression) = compression {
        result["largest_compression"] = compression;
    }
    let plastic = plastic_strains(state);
    if plastic.iter().any(|&p| p > 0.0) {
        result["plastic_strains"] = json!(plastic);
    }
    Ok(result)
}

fn points(problem: &SolidProblem, state: &SolidState, dim: usize) -> Value {
    let cells = problem.elements().iter().zip(&state.points).enumerate();
    let each = cells.flat_map(|(cell, (element, points))| {
        element
            .points()
            .zip(points)
            .map(move |((position, _), point)| {
                json!({"cell": cell, "position": plane(position, dim),
                "stress": components(&point.stress, dim),
                "plastic_strain": point.plastic_strain})
            })
    });
    json!(each.collect::<Vec<_>>())
}
