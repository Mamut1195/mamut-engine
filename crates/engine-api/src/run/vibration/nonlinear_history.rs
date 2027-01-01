//! `timeHistory` where the elements can yield, crack, or slide.
use super::super::advanced::{invalid, mass_kind, prepare_mass, rows};
use super::super::concrete_members::slabs::punching::Watch;
use super::super::nonlinear;
use super::super::scale::Turns;
use super::extremes::Extremes;
use super::instants::{self, States};
use super::time_history::{excitations, Term};
use super::*;
use crate::analysis_input::TimeHistory;
use crate::vibration::mode_count;
use crate::vibration::time_history::{DampingState, Nonlinear};
use engine_analysis::dynamics::nonlinear_history::{
    DampedMode, NonlinearHistory, NonlinearHistoryOptions,
};
use engine_analysis::dynamics::ritz_error::MAX_RITZ_ERROR;
use engine_analysis::modal::Modal;

/// Instant with the greatest force on the ground along a direction.
struct Peak {
    direction: [f64; 3],
    force: f64,
    index: usize,
    case: Value,
}

/// Integrates from the equilibrium with `static_loads`, and reads every case at each instant.
pub(super) fn execute(
    context: MethodContext<'_>,
    o: &TimeHistory,
    own: &Nonlinear,
) -> Result<(), Failure> {
    let MethodContext {
        execution: e,
        members,
        shells,
        cuts,
        contributions,
        cancel,
        progress,
        document,
        total,
        ..
    } = context;
    let kind = mass_kind(&o.mass_kind)?;
    let gravity = super::super::static_state::terms(e, &o.static_loads)?;
    let source = o.mass_source.as_ref().map(|s| &s.0);
    let Some(Object(direct)) = &o.direct else {
        return Err(invalid("timeHistory: `nonlinear` needs `direct`."));
    };
    // What is not linear works at rest as in the first instant.
    let rest = nonlinear::rest_elements(e, members, shells)?;
    let site = Site {
        execution: e,
        members,
        shells,
        cuts,
        contributions: &rest,
        cancel,
    };
    let static_loads: Vec<_> = gravity
        .iter()
        .map(|(case, factor)| (CaseRef((*case).into()), *factor))
        .collect();
    let mut modes = vec![];
    if o.mode_count.is_some() {
        let held = if own.damping_state == Some(DampingState::AfterStaticLoads) {
            // Apart, because the rest of the damping is that of the structure without loads.
            let mut system = nonlinear::system(e, members, shells, contributions, cancel)?;
            let (tolerance, most) = (own.tolerance, own.max_iterations);
            let mut check = || check_cancel(cancel);
            let held = system.tangents_under(&static_loads, tolerance, most, &mut check);
            let held = site.done(held)?.into_iter();
            Some(held.map(|(at, k)| nonlinear::resting(at, k)).collect())
        } else {
            None
        };
        let none = &mut json!({});
        let mut system = nonlinear::at_rest(e, members, shells, contributions, source, held, none)?;
        let count = mode_count(o.mode_count)?;
        let direction = [[1.0, 0.0, 0.0]];
        let check = || check_cancel(cancel);
        let found = Modal::run_with_check(&mut system, count, kind, &direction, |_| Ok(()), check);
        let found = site.done(found)?;
        let ratios = o.mode_damping.as_deref().unwrap_or(&[]);
        if !ratios.is_empty() && ratios.len() != count {
            return Err(invalid(
                "timeHistory: give one ratio of `mode_damping` per mode.",
            ));
        }
        let free = system.constraints().free_dofs();
        for (i, mode) in found.modes.iter().enumerate() {
            let ratio = o.damping.or(ratios.get(i.min(count - 1)).copied());
            modes.push(DampedMode {
                shape: free
                    .iter()
                    .map(|d| mode.global_shape[d.0 as usize])
                    .collect(),
                angular_frequency: mode.angular_frequency,
                ratio: ratio.unwrap_or(0.0),
            });
        }
    }
    let mut linear = nonlinear::linear(e, members, contributions)?;
    prepare_mass(e, members, contributions, &mut linear, source, document)?;
    let mut system = nonlinear::join(linear, e, members, shells, cancel)?;
    let dampers: Vec<_> = direct.dampers.iter().chain(&own.dampers).collect();
    let names: Vec<_> = dampers.iter().map(|d| d.0.id.as_str()).collect();
    let energy_groups = own
        .energy_groups
        .as_deref()
        .map(|asked| instants::groups(asked, &site, &direct.part_damping, &names, contributions));
    let options = NonlinearHistoryOptions {
        energy_groups: energy_groups.transpose()?,
        mass_kind: kind,
        gravity: static_loads,
        damping: site
            .damping(o.rayleigh.as_ref(), &direct.dampers, &direct.part_damping)?
            .0,
        modes,
        dashpots: own.dampers.iter().map(|d| d.0.power()).collect(),
        rule: direct.rule()?,
        time_step: o.time_step,
        steps: o.step_count(),
        substeps: direct.substeps.unwrap_or(1),
        tolerance: own.tolerance,
        max_iterations: own.max_iterations,
        ritz_vectors: own.ritz_vectors,
        ritz_tolerance: own.ritz_tolerance,
        observed: o.history_nodes.iter().map(|id| NodeId(*id)).collect(),
    };
    let frequencies = options.modes.iter().map(|m| m.angular_frequency);
    let periods: Vec<_> = frequencies.map(|w| std::f64::consts::TAU / w).collect();
    let ratios: Vec<_> = options.modes.iter().map(|m| m.ratio).collect();
    let terms = excitations(o)?;
    let loads: Vec<_> = terms.iter().map(Term::history).collect();

    let motions: Vec<_> = o.motions.iter().map(|m| m.0.direction).collect();
    let axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let loaded = motions.is_empty() || !o.forces.is_empty();
    let wanted = motions.iter().chain(axes.iter().filter(|_| loaded));
    let mut peaks: Vec<_> = wanted
        .map(|direction| Peak {
            direction: *direction,
            force: -1.0,
            index: 0,
            case: Value::Null,
        })
        .collect();
    let mut extremes = Extremes::default();
    let mut actions: Vec<(u32, Vec<Value>)> =
        o.history_members.iter().map(|id| (*id, vec![])).collect();
    let mut start = [0.0; 3];
    let mut watch = Watch::new(e)?;
    let mut states = own.histories.as_ref().map(|h| States::new(&h.0, e));
    let turns = own
        .rotation_limit
        .map(|limit| (limit, Turns::of_structure(e)));
    let mut fallen: Option<EngineError> = None;
    let mut broken = None;
    let found = NonlinearHistory::run_with_check(
        &mut system,
        &loads,
        &options,
        &mut |system, now| {
            let time = now.index as f64 * o.time_step;
            let mut read = || -> Result<Option<Value>, Failure> {
                let mut loads = Vec::with_capacity(now.cases.len());
                for (case, factor) in now.cases {
                    loads.push((nonlinear::case_index(e, &case.0)?, *factor));
                }
                let case = nonlinear::snapshot(
                    system,
                    (members, shells, cuts),
                    e,
                    &nonlinear::Accepted {
                        case: "",
                        factor: 1.0,
                        loads: &loads,
                        forces: &[],
                        free_displacements: now.free_displacements,
                        element_states: now.element_states,
                    },
                )?;
                if let Some((limit, turns)) = &turns {
                    if let Some(turn) = turns.greatest(&case, *limit) {
                        let what = format!("{} {}", turn.kind, turn.id);
                        let place = match turn.kind {
                            "node" => "node_id",
                            "shell" => "shell_id",
                            _ => "member_id",
                        };
                        let cause = if now.index == 0 {
                            format!(
                                "The {what} turns {:.4} rad with `static_loads` alone, above `rotation_limit`, {limit}.",
                                turn.angle
                            )
                        } else {
                            format!(
                                "The {what} turns {:.4} rad at {time:.4} s, above `rotation_limit`, {limit}.",
                                turn.angle
                            )
                        };
                        let error = EngineError::new("ENG-E-0010", cause)
                            .with("limit", "rotation_limit")
                            .with("rotation", turn.angle)
                            .with("rotation_limit", *limit)
                            .with("time", time)
                            .with(place, turn.id as usize);
                        if now.index == 0 {
                            return Err(error.into());
                        }
                        fallen = Some(error);
                        return Ok(None);
                    }
                }
                extremes.add(&case, cuts)?;
                if let Some(watch) = &mut watch {
                    watch.look(&case, "time", time, json!({}))?;
                }
                if let Some(states) = &mut states {
                    states.see(now.index, &case);
                }
                if now.index > 0 {
                    step(cancel, progress, "timeHistoryStep", 3 + now.index, total)?;
                }
                Ok(Some(case))
            };
            let case = match read() {
                Ok(Some(case)) => case,
                Ok(None) => return Ok(fallen.clone()),
                Err(failure) => {
                    broken = Some(failure);
                    return Err(EngineError::new("ENG-E-0012", "Unreadable instant."));
                }
            };
            for (id, rows) in &mut actions {
                let members = case["members"].as_array().into_iter().flatten();
                let own = members.filter(|m| m["id"].as_u64() == Some(u64::from(*id)));
                rows.extend(own.map(|m| m["end_forces_local"].clone()));
            }
            if now.index == 0 {
                start = now.base_force;
            }
            for peak in &mut peaks {
                let along = (0..3).map(|i| peak.direction[i] * (now.base_force[i] - start[i]));
                let force = along.sum::<f64>().abs();
                if force > peak.force {
                    (peak.force, peak.index, peak.case) = (force, now.index, case.clone());
                }
            }
            Ok(None)
        },
        &mut || check_cancel(cancel),
    );
    cancel.check()?;
    if let Some(failure) = broken {
        return Err(failure);
    }
    let found = found?;
    step(cancel, progress, "timeHistory", total - 2, total)?;

    let mut cases = extremes.finish();
    // Along the axes only where there is some force, as in the linear analysis.
    let (given, added) = peaks.split_at(motions.len());
    let most = added.iter().fold(0.0, |m: f64, p| m.max(p.force));
    let kept = added.iter().filter(|p| p.force > 1e-6 * most);
    let mut listed = vec![];
    for (i, peak) in given.iter().chain(kept).enumerate() {
        let name = format!("peak{}", i + 1);
        let mut case = peak.case.clone();
        case["case"] = json!(name);
        cases.push(case);
        listed.push(
            json!({"case": name, "time": peak.index as f64 * o.time_step,
            "direction": peak.direction}),
        );
    }
    document["cases"] = Value::Array(cases);
    let nodes = found.motion.iter().map(|(id, [u, v, a])| {
        with_arrays(
            json!({"id": id.0}),
            [
                ("displacements", rows(u.clone())),
                ("velocities", rows(v.clone())),
                ("accelerations", rows(a.clone())),
            ],
        )
    });
    let energy = found.energy.iter();
    let energy = energy.map(|e| [e.kinetic, e.strain, e.damped, e.input]);
    let dampers = dampers.iter().zip(&found.damper_forces);
    let stopped = found.stopped.map(|error| error.message);
    let mut history = with_arrays(
        json!({"time_step": o.time_step, "periods": [], "mass_fractions": [],
            "iterations": found.iterations, "stopped": stopped}),
        [
            ("base_shear", rows(found.base_force.clone())),
            ("peaks", listed),
            ("nodes", nodes.collect()),
            ("energy", rows(energy.collect())),
            (
                "dampers",
                dampers
                    .map(|(d, forces)| {
                        let mut found = d.0.identity();
                        found["forces"] = json!(forces);
                        found
                    })
                    .collect(),
            ),
        ],
    );
    history["members"] = actions
        .into_iter()
        .map(|(id, forces)| with_arrays(json!({"id": id}), [("end_forces_local", forces)]))
        .collect();
    if own.damping_state.is_some() {
        history["periods"] = json!(periods);
        history["damping_ratios"] = json!(ratios);
    }
    if let (Some(residual), Some((count, error))) = (found.ritz_residual, &found.ritz_error) {
        history["ritz_residual"] = json!(residual);
        history["ritz_vectors"] = json!(count);
        history["ritz_error"] = json!({"displacements": error.displacements,
            "accelerations": error.accelerations, "base_shear": error.base_force,
            "reference": error.reference, "settled": error.settled});
        let limit = own.ritz_tolerance.unwrap_or(MAX_RITZ_ERROR);
        if !error.settled || error.greatest() > limit {
            let trust = match error.settled {
                true => "",
                false => " Those are not enough to measure it, and it can be greater.",
            };
            push_warning(document, "API-W-RITZ-VECTORS", format!(
                "The error of the {count} Ritz vectors, measured against {}, is {:.1e} in displacements, {:.1e} in accelerations, and {:.1e} in the base shear, over the greatest of each. The limit is {limit}.{trust} Give ritz_tolerance instead of ritz_vectors, or neither for the direct integration.",
                error.reference, error.displacements, error.accelerations, error.base_force
            ));
        }
    }
    if let Some(cause) = &stopped {
        let last = found.energy.len().saturating_sub(1) as f64 * o.time_step;
        let cause = match fallen {
            Some(_) => format!("The response ends at {last:.4} s, because small rotations no longer describe it. {cause}"),
            None => format!("The response ends at {last:.4} s: no equilibrium was found in the next step with smaller ones. {cause}"),
        };
        let mut warning = diagnostic("API-W-HISTORY-STOPPED", "warning", cause);
        if let Some(error) = fallen {
            let found = Failure::from(error).1;
            warning.data = found.into_iter().flat_map(|d| d.data).collect();
        }
        push_diagnostic(document, warning);
    }
    if let Some(states) = states {
        history["histories"] = states.finish(e);
    }
    if let Some(asked) = &own.energy_groups {
        let groups = asked.iter().zip(&found.energy_groups);
        history["energy_groups"] = groups
            .map(|(Object(g), e)| json!({"id": g.id, "work": e.work, "damped": e.damped}))
            .collect();
        if e.elements.iter().any(|beam| beam.hinges != [None, None]) {
            history["hinge_energy"] = json!(found.hinge_energy);
        }
    }
    document["time_history"] = history;
    Watch::finish(watch, document);
    step(cancel, progress, "recovery", total - 1, total)
}
