//! `raft`: every combination on layered ground that only pushes, each one on its own.
use super::advanced::{check_cancel, combined_loads, loaded_view};
use super::*;
use crate::rafts::Raft;
use crate::shells::Built;
use engine_analysis::patches::{Patches, Share};
use engine_contracts::MemberLoad;
use engine_core::EResult;
use engine_geo::raft::{Contact, Coupled, Raft as Ground, SlabResponse};
use engine_geo::settlement;

pub(crate) fn budget(execution: &input::Execution) -> usize {
    execution.model.combinations.len() + 5
}

pub(crate) fn execute(context: MethodContext<'_>) -> Result<(), Failure> {
    let MethodContext {
        execution,
        members,
        shells,
        cuts,
        system,
        cancel,
        progress,
        document,
        total,
        ..
    } = context;
    let Analysis::Raft {
        options: input::Object(o),
    } = &execution.analyses[0]
    else {
        return Err(ApiError::InvalidInput("Inconsistent analysis adapter".into()).into());
    };
    let raft = Raft::new(execution, o)?;
    let places: BTreeMap<u32, usize> = shells.iter().zip(0..).map(|(s, i)| (s.id().0, i)).collect();
    let own = raft.ids().filter_map(|id| places.get(&id).copied());
    let own: Vec<usize> = own.collect();
    let mut shares = Vec::with_capacity(own.len());
    for (shell, cell) in own.iter().zip(&raft.cells) {
        shares.push(share(&shells[*shell], down(1.0 / cell.area()), system)?);
    }
    let patches = Patches::new(system, shares, &mut || check_cancel(cancel));
    cancel.check()?;
    let patches = patches.map_err(|mut error| {
        if error.code == "ENG-E-0006" && o.is_smooth() {
            error.message += " The raft has no `friction`: give it, or supports that hold the \
                structure horizontally.";
        }
        error
    })?;
    let profile = o.profile();
    let layers = settlement::Ground::new(o.layers()?, &profile, 0.0)?;
    let ground = Ground::new(&layers, &raft.cells)?;
    step(cancel, progress, "ground", 4, total)?;
    let moduli = vec![raft.modulus; raft.cells.len()];
    let mut results = Vec::new();
    for (index, combination) in execution.model.combinations.iter().enumerate() {
        let solve = || -> Result<Value, Failure> {
            let terms: Vec<_> = combination
                .terms
                .iter()
                .map(|t| (t.case.as_str(), t.factor))
                .collect();
            let cases: Vec<_> = terms
                .iter()
                .map(|(case, factor)| (CaseRef((*case).into()), *factor))
                .collect();
            let check = &mut || check_cancel(cancel);
            let loaded = patches.load(system, &cases, check)?;
            let slab = SlabResponse {
                moduli: &moduli,
                settlements: &patches.settlements(&loaded)?,
                flexibility: &|forces| patches.settle(forces, &mut || check_cancel(cancel)),
            };
            let coupled = ground.couple(&slab, Contact::NoTension)?;
            let member_loads = combined_loads(members, execution, &terms)?;
            let views: Vec<_> = members
                .iter()
                .zip(&member_loads)
                .map(|(m, loads)| loaded_view(m, loads))
                .collect();
            let mut loads = crate::shells::scaled_loads(shells, &execution.model.cases, &terms)?;
            for ((shell, cell), force) in own.iter().zip(&raft.cells).zip(&coupled.corrections) {
                loads[*shell].push(down(force / cell.area()));
            }
            let surfaces = crate::shells::views_with(shells, loads.iter().map(Vec::as_slice));
            let found = patches.recover(
                system,
                CaseRef(combination.id.clone()),
                loaded,
                &coupled.corrections,
                (&views, &surfaces),
                cuts,
                &mut || check_cancel(cancel),
            )?;
            let mut json = case_json(&found);
            json["raft"] = raft_json(&raft, &coupled, slide(&own, shells, &found)?);
            Ok(json)
        };
        let solved = solve();
        cancel.check()?;
        let solved = solved.map_err(|Failure(status, mut diagnostics)| {
            for found in &mut diagnostics {
                let id = &combination.id;
                found.entities.push(json!({"kind": "case", "id": id}));
                found.cause = format!("Combination {id}: {}", found.cause);
            }
            Failure(status, diagnostics)
        })?;
        results.push(json!({"id": combination.id, "results": solved}));
        step(cancel, progress, "combinations", index + 5, total)?;
    }
    document["combinations"] = json!(results);
    Ok(())
}

/// Even force on a shell toward the ground, N/m².
fn down(pressure: f64) -> MemberLoad {
    MemberLoad::Surface {
        force_per_area: [0.0, 0.0, -pressure],
    }
}

fn share(shell: &Built, unit: MemberLoad, system: &LinearSystem<Backend>) -> EResult<Share> {
    let forces = shell.with_ctx(|ctx| shell.element().load_vector(ctx, &unit))?;
    let dofs = shell.element().dofs_per_node();
    let mut share = Vec::with_capacity(shell.nodes().len());
    for (node, forces) in shell.nodes().iter().zip(forces.chunks_exact(dofs.len())) {
        for (dof, force) in dofs.iter().zip(forces) {
            if *force != 0.0 {
                share.push((system.dof_map().global_index(*node, *dof)?, *force));
            }
        }
    }
    Ok(share)
}

/// Horizontal force of the friction on the slab, N.
fn slide(own: &[usize], shells: &[Built], found: &CaseResults) -> EResult<[f64; 2]> {
    let nodes: BTreeMap<_, _> = found
        .nodes
        .iter()
        .map(|n| (n.id, n.displacements))
        .collect();
    let mut force = [0.0; 2];
    for shell in own.iter().map(|i| &shells[*i]) {
        let u = shell.nodes().iter().filter_map(|n| nodes.get(n));
        let u: Vec<f64> = u.flatten().copied().collect();
        let k = shell.with_ctx(|ctx| shell.element().ground_stiffness(ctx))?;
        for (i, row) in k.values().chunks_exact(u.len()).enumerate() {
            if let Some(sum) = force.get_mut(i % 6) {
                *sum -= row.iter().zip(&u).map(|(k, u)| k * u).sum::<f64>();
            }
        }
    }
    Ok(force)
}

fn raft_json(raft: &Raft<'_>, found: &Coupled, [x, y]: [f64; 2]) -> Value {
    let (mut force, mut pressed, mut area) = (0.0, 0.0, 0.0);
    for (cell, pressure) in raft.cells.iter().zip(&found.pressures) {
        area += cell.area();
        force += pressure * cell.area();
        if *pressure > 0.0 {
            pressed += cell.area();
        }
    }
    let extreme = |values: &[f64], key: &str| {
        let mut most: Option<(u32, f64)> = None;
        for (id, value) in raft.ids().zip(values) {
            // The first of those that only rounding makes different.
            if most.is_none_or(|(_, best)| *value > best + 1e-9 * best.abs()) {
                most = Some((id, *value));
            }
        }
        most.map(|(id, value)| json!({"shell": id, key: value}))
    };
    let rows = raft.ids().enumerate().map(|(i, id)| {
        json!({"id": id, "pressure": found.pressures[i], "settlement": found.settlements[i],
            "gap": found.ground[i] - found.settlements[i], "modulus": found.moduli[i]})
    });
    json!({"force": [x, y, force], "contact": pressed / area, "iterations": found.iterations,
        "max_pressure": extreme(&found.pressures, "pressure"),
        "max_settlement": extreme(&found.settlements, "settlement"),
        "shells": rows.collect::<Vec<_>>()})
}
