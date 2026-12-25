//! Boundary of `pushover`: options, curve, and its three states.
use super::*;
use crate::{analysis_input, input::Object};
use engine_analysis::pushover::{Pushover, PushoverOptions, PushoverState};
use engine_core::{EResult, NodeId};

pub(crate) fn budget(_: &input::Execution) -> usize {
    6
}

/// Points of the curve, an upper bound.
pub(crate) fn points(o: &analysis_input::Pushover) -> f64 {
    let mut from = 0.0;
    let mut length = 0.0;
    for &target in &o.targets {
        length += (target - from).abs() / o.step + 1.0;
        from = target;
    }
    length
}

pub(crate) fn validate(e: &input::Execution, o: &analysis_input::Pushover) -> EResult<()> {
    let invalid = crate::extensions::invalid;
    let positive = |v: f64| v.is_finite() && v > 0.0;
    if o.targets.is_empty() || !positive(o.step) || !positive(o.tolerance) {
        return Err(invalid(
            "Pushover: targets, a positive step, and a positive tolerance are required.",
        ));
    }
    let most = crate::MAX_JSON_ARRAY_ITEMS;
    if o.max_iterations == 0 || o.max_iterations as usize > most || points(o) > most as f64 {
        return Err(invalid(&format!(
            "Pushover: max_iterations and the points of the curve must be from 1 to {most}."
        )));
    }
    let exists = |name: &str| e.model.cases.iter().any(|case| case.name == name);
    if !exists(&o.lateral) || o.gravity.iter().any(|term| !exists(&term.0.case)) {
        return Err(EngineError::new("ENG-E-0003", "Pushover: missing case."));
    }
    let control = &o.control.0;
    let (node, dof) = (NodeId(control.node), control.dof.dof());
    let found = e.model.nodes.iter().find(|n| n.id == node);
    let held = |n: NodeId, d| n == node && d == dof;
    if !found.is_some_and(|n| n.dofs.contains(&dof))
        || e.model
            .supports
            .iter()
            .any(|s| s.restrained.iter().any(|&d| held(s.node, d)))
        || e.prescribed.iter().any(|p| held(p.node, p.dof))
    {
        return Err(invalid(
            "Pushover: control must be a displacement of the model without support.",
        ));
    }
    if !e.model.combinations.is_empty()
        || !e.diaphragms.is_empty()
        || e.temperature.iter().any(|case| !case.is_empty())
    {
        return Err(EngineError::new(
            "ENG-E-0013",
            "Pushover: combinations, diaphragms, and temperature are not supported.",
        ));
    }
    // An elastic bar would leave its own axial load out of the overturning.
    let space = |m: &engine_model::Member| {
        let node = e.model.nodes.iter().find(|n| n.id == m.nodes[0]);
        node.is_some_and(|n| n.dim == engine_core::Dim::D3)
    };
    let mut members = e.model.members.iter().zip(&e.elements);
    let bends = |kind: &str, m| match kind {
        "" => space(m),
        kind => crate::fibers::is(kind) || kind == "frame3d.euler_elastic",
    };
    if o.second_order && members.any(|(m, b)| !bends(&b.kind, m)) {
        return Err(EngineError::new(
            "ENG-E-0013",
            "Pushover: second_order needs every member to be frame2d.fiber, frame3d.fiber, or frame3d.euler_elastic; in the plane, use fibers with a law of kind elastic for the elastic ones.",
        ));
    }
    Ok(())
}

pub(crate) fn execute(context: MethodContext<'_>) -> Result<(), Failure> {
    let MethodContext {
        execution: e,
        members,
        cuts,
        contributions,
        cancel,
        progress,
        document,
        total,
        ..
    } = context;
    let Some(Analysis::Pushover { options: Object(o) }) = e.analyses.first() else {
        return Err(EngineError::new("ENG-E-0012", "Inconsistent pushover dispatch.").into());
    };
    let mut system = nonlinear::system(e, members, &[], contributions, cancel)?;
    let (node, dof) = (NodeId(o.control.0.node), o.control.0.dof.dof());
    let map = system.linear_system().dof_map();
    let control = map.global_index(node, dof)?;
    let lateral = CaseRef(o.lateral.clone());
    let pattern = system.linear_system().global_force(&lateral, 1.0)?;
    let mut along = 0.0;
    for (index, force) in pattern.iter().enumerate() {
        if map.label(engine_core::DofIndex(index as u32))?.1 == dof {
            along += force;
        }
    }
    let gravity = o.gravity.iter();
    let options = PushoverOptions {
        gravity: gravity
            .map(|term| (CaseRef(term.0.case.clone()), term.0.factor))
            .collect(),
        lateral,
        control,
        targets: o.targets.clone(),
        step: o.step,
        tolerance: o.tolerance,
        max_iterations: o.max_iterations,
    };
    let result = Pushover::run_with_check(&mut system, &options, &mut || {
        cancel
            .check()
            .map_err(|_| EngineError::new("ENG-E-0012", "Cancellation requested by the facade"))
    });
    cancel.check()?;
    let result = result?;
    step(cancel, progress, "pushover", 4, total)?;
    let mut cases = Vec::with_capacity(3);
    let states: [(&str, &PushoverState); 3] = [
        ("gravity", &result.gravity),
        ("peak", &result.peak),
        ("final", &result.last),
    ];
    for (name, state) in states {
        cancel.check()?;
        let mut loads = Vec::new();
        for (case, factor) in options
            .gravity
            .iter()
            .chain([&(options.lateral.clone(), state.load_factor)])
        {
            loads.push((nonlinear::case_index(e, &case.0)?, *factor));
        }
        cases.push(nonlinear::snapshot(
            &system,
            (members, &[], cuts),
            e,
            &nonlinear::Accepted {
                case: name,
                factor: state.load_factor,
                loads: &loads,
                free_displacements: &state.free_displacements,
                element_states: &state.element_states,
            },
        )?);
    }
    document["cases"] = Value::Array(cases);
    let steps = result.steps.iter().map(|s| {
        json!({"displacement": s.displacement, "load_factor": s.load_factor,
            "lateral_force": s.load_factor * along, "iterations": s.iterations})
    });
    let stopped = result.stopped.map(|error| error.message);
    if let Some(cause) = &stopped {
        let reached = result.steps.last().map_or(0.0, |s| s.displacement);
        push_warning(document, "API-W-PUSHOVER-STOPPED", format!(
            "The curve ends at {reached:.4e}, before the last target: no equilibrium was found with smaller steps or farther ahead. If `final` shows concrete crushed well past its last strain, the structure has collapsed; otherwise, change step. {cause}"
        ));
    }
    document["pushover"] = with_arrays(
        json!({"control": {"node": node.0, "dof": format!("{dof:?}")}, "stopped": stopped}),
        [("steps", steps.collect())],
    );
    step(cancel, progress, "recovery", 5, total)
}
