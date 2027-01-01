//! Adapters for domain methods.
use super::*;
use crate::analysis_input::{Analysis, MassSource, Table};
use crate::input::Object;
use engine_analysis::buckling::BucklingLinear;
use engine_analysis::results::{SecondOrderMember, SecondOrderState};
use engine_analysis::spectrum::AccidentalTorsion;
use engine_analysis::time_history::{self, TimeHistory};
use engine_analysis::{modal::Modal, pdelta, spectrum};
use engine_assembly::GeometricProducer;
use engine_contracts::{MassKind, MemberLoad};
use engine_core::{DofIndex, MemberId, NodeId};
use engine_elements_truss::LinearTruss;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn invalid(message: impl Into<String>) -> Failure {
    ApiError::InvalidInput(message.into()).into()
}
pub(super) fn mass_kind(kind: &str) -> Result<MassKind, Failure> {
    match kind {
        "lumped" => Ok(MassKind::Lumped),
        "consistent" => Ok(MassKind::Consistent),
        _ => Err(invalid("mass_kind requires lumped or consistent")),
    }
}
pub(super) fn bounded_steps(n: usize) -> Result<(), Failure> {
    if n == 0 || n > crate::MAX_JSON_ARRAY_ITEMS {
        return Err(invalid(format!(
            "Steps/modes require 1..={}",
            crate::MAX_JSON_ARRAY_ITEMS
        )));
    }
    Ok(())
}
// Domain callbacks use EResult; the facade translates cancellation
// before propagating its internal marker, preserving its own status/code.
fn checkpoint(
    cancel: &CancelToken,
    progress: &mut dyn FnMut(Progress),
    stage: &'static str,
    completed: usize,
    total: usize,
) -> engine_core::EResult<()> {
    // Modes added to those requested do not count: the last event is of the document.
    step(cancel, progress, stage, completed.min(total - 1), total)
        .map_err(|_| EngineError::new("ENG-E-0012", "Cancellation requested by the facade"))
}
pub(super) fn check_cancel(cancel: &CancelToken) -> engine_core::EResult<()> {
    cancel
        .check()
        .map_err(|_| EngineError::new("ENG-E-0012", "Cancellation requested by the facade"))
}
/// Warns if the modes of `document` are more than the `requested` ones.
pub(super) fn added_modes(
    document: &mut Value,
    requested: usize,
    modes: usize,
) -> Result<(), Failure> {
    bounded_steps(modes)?;
    if modes > requested {
        push_warning(document, "API-W-MODES-ADDED", format!(
            "Modes requested: {requested}. Modes returned: {modes}. Mode {requested} has others with the same frequency, and all of them are needed for their mass."
        ));
    }
    Ok(())
}
pub(super) fn prepare_mass(
    execution: &input::Execution,
    members: &[Member],
    contributions: &[ElementContribution],
    system: &mut LinearSystem<Backend>,
    source: Option<&MassSource>,
    document: &mut Value,
) -> Result<(), Failure> {
    let Some(source) = source else { return Ok(()) };
    if !execution.model.masses.is_empty() {
        return Err(invalid(
            "Declare nodal masses or mass_source, without mixing sources",
        ));
    }
    let terms = mass_terms(execution, source)?;
    push_warning(document, "API-W-MASS-PROJECTION", "#86: mass from loads has no tolerance for negative projection; gravity not aligned with the axes may cause rejection due to rounding. Suction is rejected with ENG-E-0010.".into());
    let mut model = execution.model.clone();
    let mut masses = vec![];
    for (name, factor) in terms {
        masses.extend(match source.method.as_str() {
            "masses_from_case" => {
                let case = model
                    .cases
                    .iter()
                    .find(|c| c.name == name)
                    .ok_or_else(|| EngineError::new("ENG-E-0003", "Missing mass case"))?;
                engine_loads::mass::masses_from_case(
                    system.dof_map(),
                    case,
                    factor,
                    source.direction,
                    source.gravity,
                )?
            }
            "system_case" | "masses_from_system_case" => {
                engine_loads::mass::masses_from_system_case(
                    system,
                    &CaseRef(name.into()),
                    factor,
                    source.direction,
                    source.gravity,
                )?
            }
            _ => {
                return Err(invalid(
                    "mass_source.method requires masses_from_case or system_case",
                ))
            }
        });
    }
    model.masses = masses;
    // The rebuild keeps the joint forces of a uniform temperature: a static state may
    // need them. There is no thermal mass formula.
    let model = super::temperature::model_for_system(&model, members, &execution.temperature)?;
    *system = linear_system(execution, &model, contributions)?;
    Ok(())
}

/// Cases of the mass and their factors, checked so that no mass counts twice.
fn mass_terms<'a>(
    execution: &input::Execution,
    source: &'a MassSource,
) -> Result<Vec<(&'a str, f64)>, Failure> {
    let mut terms = vec![(source.case.as_str(), source.factor)];
    let added = source.additional_cases.iter();
    terms.extend(added.map(|Object(term)| (term.case.as_str(), term.factor)));
    let mut weighed = None;
    for (i, (name, _)) in terms.iter().enumerate() {
        if terms[..i].iter().any(|(earlier, _)| earlier == name) {
            return Err(EngineError::new(
                "ENG-E-0002",
                format!("Mass from loads: case {name} is repeated."),
            )
            .into());
        }
        if case_has_temperature(execution, name) {
            // Its equivalent forces are self-balanced: they are not weight.
            return Err(EngineError::new(
                "ENG-E-0013",
                "Mass from loads: the source case has temperature, which has no mass.",
            )
            .into());
        }
        let mut cases = execution.model.cases.iter().zip(&execution.has_area_loads);
        if source.method == "masses_from_case"
            && cases.any(|(case, has)| case.name == *name && *has)
        {
            return Err(invalid(format!(
                "Mass from loads: case {name} has area_loads, which masses_from_case leaves out; use system_case"
            )));
        }
        let mut cases = execution.model.cases.iter().zip(&execution.shell_loads);
        if source.method == "masses_from_case"
            && cases.any(|(case, loads)| case.name == *name && !loads.is_empty())
        {
            return Err(invalid(format!(
                "Mass from loads: case {name} has varying_loads or edge_loads, which masses_from_case leaves out; use system_case"
            )));
        }
        let mut cases = execution.model.cases.iter().zip(&execution.self_weight);
        if cases.any(|(case, own)| case.name == *name && own.is_some()) {
            if source.method == "masses_from_case" {
                return Err(invalid(format!(
                    "Mass from loads: case {name} has self_weight, which masses_from_case leaves out; use system_case"
                )));
            }
            if let Some(first) = weighed.replace(name) {
                return Err(invalid(format!(
                    "Mass from loads: cases {first} and {name} have self_weight, so the mass of the structure would count twice"
                )));
            }
        }
    }
    Ok(terms)
}

pub(super) fn reject_combinations(execution: &input::Execution) -> Result<(), Failure> {
    if !execution.model.combinations.is_empty() {
        return Err(invalid(
            "Load combinations require linearStatic or pDeltaCombinations",
        ));
    }
    Ok(())
}

/// `true` when `case` carries a non-empty temperature list.
fn case_has_temperature(execution: &input::Execution, case: &str) -> bool {
    let cases = execution.model.cases.iter();
    let heated = execution.temperature.iter().map(|loads| !loads.is_empty());
    let shells = execution.shell_loads.iter();
    let heated = heated
        .zip(shells)
        .map(|(member, s)| member || !s.temperatures.is_empty());
    cases
        .zip(heated)
        .any(|(item, heated)| item.name == case && heated)
}

/// Span loads and temperature of `case`, multiplied by its `factor`.
fn scaled_loads(
    m: &Member,
    execution: &input::Execution,
    (case, factor): (&str, f64),
) -> Result<Vec<MemberLoad>, EngineError> {
    // An unknown case has no loads here; the analysis reports it with ENG-E-0003.
    let Some(case) = execution.model.cases.iter().position(|c| c.name == case) else {
        return Ok(Vec::new());
    };
    let mut loads: Vec<_> = m.loads.get(case).into_iter().flatten().cloned().collect();
    // A frame already holds its temperature among its span loads.
    if let Some(Some(change)) = m.temperature.get(case) {
        loads.push(MemberLoad::InitialStrain {
            axial: change.alpha_per_kelvin * change.delta_t_kelvin,
            curvature: [0.0; 2],
        });
    }
    loads.iter().map(|load| load.scaled(factor)).collect()
}

/// Span loads and temperature of several cases together, each one multiplied by its factor.
fn reference_loads(
    m: &Member,
    execution: &input::Execution,
    terms: &[(&str, f64)],
) -> Result<Vec<MemberLoad>, EngineError> {
    let mut loads = Vec::new();
    for &term in terms {
        loads.extend(scaled_loads(m, execution, term)?);
    }
    Ok(loads)
}

/// Loads of several cases together on a member, each one multiplied by its factor.
pub(super) struct CombinedLoads {
    loads: Vec<MemberLoad>,
    /// A bar takes its temperature in its own recovery, not as a span load.
    bar: Option<LinearTruss>,
}

pub(super) fn combined_loads(
    members: &[Member],
    execution: &input::Execution,
    terms: &[(&str, f64)],
) -> Result<Vec<CombinedLoads>, EngineError> {
    members
        .iter()
        .map(|m| {
            let mut loads = reference_loads(m, execution, terms)?;
            let bar = super::temperature::strained_bar(m, &mut loads)?;
            Ok(CombinedLoads { loads, bar })
        })
        .collect()
}

pub(super) fn loaded_view<'a>(m: &'a Member, combined: &'a CombinedLoads) -> MemberRecovery<'a> {
    MemberRecovery {
        element: match &combined.bar {
            Some(bar) => bar,
            None => m.element.as_ref(),
        },
        loads: &combined.loads,
        ..unloaded_view(m)
    }
}

pub(super) fn unloaded_view(m: &Member) -> MemberRecovery<'_> {
    MemberRecovery {
        id: m.id,
        nodes: &m.nodes,
        element: m.element.as_ref(),
        dim: m.dim,
        params: &m.params,
        committed: &[],
        loads: &[],
        stations: m.stations.as_deref(),
    }
}

/// Kg producers of every member, with the span loads and temperature of the reference
/// cases at their factors: both change the axial force along the member.
pub(super) fn geometric_producers(
    members: &[Member],
    shells: &[crate::shells::Built],
    contributions: &[ElementContribution],
    system: &LinearSystem<Backend>,
    execution: &input::Execution,
    reference: &[(&str, f64)],
    cancel: &CancelToken,
) -> Result<Vec<GeometricProducer>, Failure> {
    let mut producers = Vec::with_capacity(members.len());
    for (m, contribution) in members.iter().zip(contributions) {
        cancel.check()?;
        let coords = m
            .nodes
            .iter()
            .map(|n| system.dof_map().coordinates(*n))
            .collect::<Result<Vec<_>, _>>()?;
        producers.push(pdelta::geometric_producer(
            m.element.clone(),
            &ElementCtx {
                dim: m.dim,
                coords: &coords,
                params: &m.params,
            },
            contribution.location.clone(),
            vec![0.0; m.element.state_len()],
            reference_loads(m, execution, reference)?,
        )?);
    }
    let rest = &contributions[members.len()..];
    let loads = crate::shells::scaled_loads(shells, &execution.model.cases, reference)?;
    producers.extend(crate::shells::geometric_producers(shells, rest, loads)?);
    Ok(producers)
}

/// Load cases acting together: nodes, end actions, and diagrams.
/// `reference` are the cases whose axial forces form Kg.
pub(super) fn second_order_results(
    state: &SecondOrderState<'_>,
    reference: &[(&str, f64)],
    system: &LinearSystem<Backend>,
    members: &[Member],
    (shells, cuts): (&[crate::shells::Built], &Cuts),
    execution: &input::Execution,
    cancel: &CancelToken,
) -> Result<CaseResults, Failure> {
    let terms: Vec<_> = state
        .terms
        .iter()
        .map(|(c, f)| (c.0.as_str(), *f))
        .collect();
    let references = members
        .iter()
        .map(|m| reference_loads(m, execution, reference))
        .collect::<Result<Vec<_>, _>>()?;
    let loads = combined_loads(members, execution, &terms)?;
    let views: Vec<_> = members
        .iter()
        .zip(&loads)
        .zip(&references)
        .map(|((m, loads), reference)| SecondOrderMember {
            member: loaded_view(m, loads),
            reference,
        })
        .collect();
    let surface_loads = crate::shells::scaled_loads(shells, &execution.model.cases, &terms)?;
    let shell_reference = crate::shells::scaled_loads(shells, &execution.model.cases, reference)?;
    let mut surfaces = crate::shells::views_with(shells, surface_loads.iter().map(Vec::as_slice));
    for (surface, reference) in surfaces.iter_mut().zip(&shell_reference) {
        surface.reference = reference;
    }
    let recovered =
        CaseResults::recover_second_order(state, system, &views, &surfaces, cuts, &mut || {
            check_cancel(cancel)
        });
    cancel.check()?;
    let mut recovered = recovered?;
    let joints = joints(members);
    recovered.nodes.retain(|n| !joints.contains(&n.id));
    Ok(recovered)
}

/// Interior nodes of the divided members, which no result reports as nodes.
fn joints(members: &[Member]) -> BTreeSet<NodeId> {
    let joints = members.iter().flat_map(|m| &m.joints);
    joints.map(|n| n.id).collect()
}

/// Same `API-E-INPUT` diagnostic `run` returns unless the job has one analysis.
pub(crate) fn single_analysis_diagnostic(execution: &input::Execution) -> Option<Diagnostic> {
    if execution.methods.len() == 1 {
        return None;
    }
    Some(super::diagnostic(
        "API-E-INPUT",
        "error",
        ApiError::InvalidInput("Exactly one analysis is required".into()).to_string(),
    ))
}

pub(crate) fn pdelta_budget(execution: &input::Execution) -> usize {
    if let Analysis::PDelta {
        options: input::Object(o),
    } = &execution.analyses[0]
    {
        o.max_iterations.min(crate::MAX_JSON_ARRAY_ITEMS) + 5
    } else {
        5
    }
}
pub(crate) fn buckling_budget(execution: &input::Execution) -> usize {
    if let Analysis::Buckling {
        options: input::Object(o),
    } = &execution.analyses[0]
    {
        o.mode_count.min(crate::MAX_JSON_ARRAY_ITEMS) + 6
    } else {
        6
    }
}
pub(crate) fn modal_budget(execution: &input::Execution) -> usize {
    if let Analysis::Modal {
        options: input::Object(o),
    } = &execution.analyses[0]
    {
        o.mode_count.min(crate::MAX_JSON_ARRAY_ITEMS) + 5
    } else {
        5
    }
}
pub(crate) fn spectrum_budget(execution: &input::Execution) -> usize {
    if let Analysis::Spectrum {
        options: input::Object(o),
    } = &execution.analyses[0]
    {
        let n = o.mode_count.min(crate::MAX_JSON_ARRAY_ITEMS);
        let d = o.directions.len();
        n + n.saturating_mul(d).min(crate::MAX_JSON_ARRAY_ITEMS) + d + 5
    } else {
        5
    }
}
pub(crate) fn time_history_budget(execution: &input::Execution) -> usize {
    match execution.analyses.first() {
        // Each instant after the first one is a stage.
        Some(Analysis::TimeHistory { options }) if options.0.nonlinear.is_some() => {
            options.0.step_count().saturating_add(5)
        }
        _ => 6,
    }
}

/// Combinations, then step bounds, of the methods that use Kg.
///
/// `validate` calls the same gate, once earlier errors, including assembly,
/// have not already rejected.
pub(crate) fn geometric_gate(execution: &input::Execution) -> Result<(), Failure> {
    if let Some(Analysis::PDeltaCombinations { options }) = execution.analyses.first() {
        return super::pdelta_combinations::gate(execution, &options.0);
    }
    // A spectrum solves them beside its own.
    if !matches!(execution.analyses.first(), Some(Analysis::Spectrum { .. })) {
        reject_combinations(execution)?;
    }
    match execution.analyses.first() {
        Some(Analysis::PDelta {
            options: input::Object(options),
        }) => bounded_steps(options.max_iterations)?,
        Some(Analysis::Buckling {
            options: input::Object(options),
        }) => {
            if options.mode_count > crate::MAX_JSON_ARRAY_ITEMS {
                return Err(invalid(format!(
                    "Steps/modes require 0..={}",
                    crate::MAX_JSON_ARRAY_ITEMS
                )));
            }
        }
        Some(
            Analysis::LinearStatic {}
            | Analysis::Nonlinear { .. }
            | Analysis::Pushover { .. }
            | Analysis::PDeltaCombinations { .. }
            | Analysis::Staged { .. }
            | Analysis::Raft { .. }
            | Analysis::SoilProfile { .. }
            | Analysis::ConcreteSections { .. }
            | Analysis::RetainingWalls { .. }
            | Analysis::Connections { .. }
            | Analysis::CableNetwork { .. }
            | Analysis::PowerLines { .. }
            | Analysis::Tanks { .. }
            | Analysis::CompositeBeams { .. }
            | Analysis::Silos { .. }
            | Analysis::GravityDams { .. }
            | Analysis::Masonry { .. }
            | Analysis::SteelMembers { .. }
            | Analysis::Slopes { .. }
            | Analysis::Liquefaction { .. }
            | Analysis::SheetWalls { .. }
            | Analysis::SiteResponse { .. }
            | Analysis::RecordSpectrum { .. }
            | Analysis::SoilTests { .. }
            | Analysis::GroundImprovement { .. }
            | Analysis::SoilStructure { .. }
            | Analysis::Piles { .. }
            | Analysis::Footings { .. }
            | Analysis::Solids { .. }
            | Analysis::Consolidation { .. }
            | Analysis::Modal { .. }
            | Analysis::Spectrum { .. }
            | Analysis::TimeHistory { .. }
            | Analysis::Harmonic { .. }
            | Analysis::RandomVibration { .. }
            | Analysis::MovingLoads { .. }
            | Analysis::Footfall { .. },
        )
        | None => return Ok(()),
    }
    Ok(())
}

pub(crate) fn pdelta(context: MethodContext<'_>) -> Result<(), Failure> {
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
    let Analysis::PDelta {
        options: input::Object(o),
    } = &execution.analyses[0]
    else {
        return Err(invalid("Inconsistent analysis adapter"));
    };
    geometric_gate(execution)?;
    let reference = &o.gravity.0;
    let producers = geometric_producers(
        members,
        shells,
        contributions,
        system,
        execution,
        &[(&reference.case, reference.factor)],
        cancel,
    )?;
    system.set_geometric_producers(producers)?;
    let result = pdelta::PDelta::run_with_check(
        system,
        &(CaseRef(o.gravity.0.case.clone()), o.gravity.0.factor),
        &(CaseRef(o.lateral.0.case.clone()), o.lateral.0.factor),
        pdelta::PDeltaOptions {
            tolerance: o.tolerance,
            max_iterations: o.max_iterations,
            displacement_scale: o.displacement_scale,
            rotation_scale: o.rotation_scale,
        },
        |n| {
            checkpoint(
                cancel,
                progress,
                if n == 0 { "gravity" } else { "pdeltaIteration" },
                n + 4,
                total,
            )
        },
        || check_cancel(cancel),
    );
    cancel.check()?;
    let result = result?;
    if result.inertia_uses_2x2 != Some(false) {
        push_warning(document, "API-W-PDELTA-INERTIA", "#78: 2×2 inertia uses copysign without a confirmed test (or backend has no metadata); review stability.".into());
    }
    let status = match result.outcome {
        pdelta::PDeltaOutcome::Completed => Status::Ok,
        pdelta::PDeltaOutcome::NotConverged => Status::NotConverged,
        pdelta::PDeltaOutcome::Unstable { .. } => Status::Unstable,
    };
    document["convergence"] = json!({"method":"pDelta", "status":status,
        "gravity": {"case":o.gravity.0.case,"factor":o.gravity.0.factor},
        "lateral": {"case":o.lateral.0.case,"factor":o.lateral.0.factor},
        "tolerance":o.tolerance,"max_iterations":o.max_iterations,
        "displacement_scale":o.displacement_scale,"rotation_scale":o.rotation_scale,
        "inertia": [result.inertia.0,result.inertia.1,result.inertia.2],
        "inertia_uses_2x2":result.inertia_uses_2x2,
        "iterations":result.iterations.iter().map(|i| json!({"iteration":i.iteration,
            "relative_displacement_change":i.relative_displacement_change,
            "free_residual_norm":i.free_residual_norm,"relative_free_residual":i.relative_free_residual,
                    "residual_convergence_ratio":i.residual_convergence_ratio})).collect::<Vec<_>>()});
    if status != Status::Ok {
        return Err(Failure(
            status,
            vec![diagnostic(
                if status == Status::Unstable {
                    "ENG-E-0006"
                } else {
                    "ENG-E-0007"
                },
                "error",
                "P-Delta: consulte convergence; no se emiten respuestas sin convergencia estable"
                    .into(),
            )],
        ));
    }
    let global = result
        .global_displacements
        .as_ref()
        .ok_or_else(|| EngineError::new("ENG-E-0012", "P-Delta has no displacements"))?;
    document["cases"] = json!([{"case":o.lateral.0.case,"factor":o.lateral.0.factor,
        "nodes":without(&joints(members), nodes(system, global, &result.reactions, false)?),"members":[]}]);
    let state = result
        .state()
        .ok_or_else(|| EngineError::new("ENG-E-0012", "P-Delta has no displacements"))?;
    let mut total = second_order_results(
        &state,
        &[(&reference.case, reference.factor)],
        system,
        members,
        (shells, cuts),
        execution,
        cancel,
    )?;
    // The public method name, not the one of the analysis crate.
    total.case = CaseRef(execution.methods[0].into());
    document["combinations"] = json!([{"id": total.case.0.clone(), "results": case_json(&total)}]);
    Ok(())
}

pub(crate) fn buckling(context: MethodContext<'_>) -> Result<(), Failure> {
    let MethodContext {
        execution,
        members,
        shells,
        contributions,
        system,
        cancel,
        progress,
        document,
        total,
        ..
    } = context;
    let Analysis::Buckling {
        options: input::Object(o),
    } = &execution.analyses[0]
    else {
        return Err(invalid("Inconsistent analysis adapter"));
    };
    geometric_gate(execution)?;
    let reference = &o.reference.0;
    let producers = geometric_producers(
        members,
        shells,
        contributions,
        system,
        execution,
        &[(&reference.case, reference.factor)],
        cancel,
    )?;
    system.set_geometric_producers(producers)?;
    let solved = StaticLinear::run_about_with_check(
        system,
        &[(CaseRef(o.reference.0.case.clone()), o.reference.0.factor)],
        [0.0; 3],
        &mut || check_cancel(cancel),
    )?;
    let reference = solved.cases.into_iter().next().ok_or_else(|| {
        EngineError::new("ENG-E-0012", "Buckling: the reference solution is missing.")
    })?;
    system.set_geometric_reference(&reference.free_displacements)?;
    system.set_link_load(system.global_force(&reference.case, reference.factor)?)?;
    let mut reported = 0usize;
    let result = BucklingLinear::run_with_check(system, o.mode_count, || {
        reported += 1;
        let completed = (3 + reported).min(total.saturating_sub(1));
        checkpoint(cancel, progress, "buckling", completed, total)
    })?;
    let joints = joints(members);
    let modes = result
        .modes
        .iter()
        .enumerate()
        .map(|(index, mode)| {
            let shape = nodes(system, &mode.global_shape, &[], true)?;
            let mut found = json!({
                "mode": index + 1,
                "eigenvalue": mode.eigenvalue,
                "normalization": "negative_kg",
                "shape": without(&joints, shape),
            });
            let members = super::divide::shapes(members, system, &mode.global_shape)?;
            if !members.is_empty() {
                found["members"] = json!(members);
            }
            Ok(found)
        })
        .collect::<Result<Vec<_>, Failure>>()?;
    document["buckling"] = json!({
        "rigid_mode_count": result.rigid_mode_count,
        "modes": modes,
    });
    Ok(())
}

pub(crate) fn modal(context: MethodContext<'_>) -> Result<(), Failure> {
    let MethodContext {
        execution,
        members,
        contributions,
        system,
        cancel,
        progress,
        document,
        total,
        ..
    } = context;
    reject_combinations(execution)?;
    let Analysis::Modal {
        options: input::Object(o),
    } = &execution.analyses[0]
    else {
        return Err(invalid("Inconsistent analysis adapter"));
    };

    bounded_steps(o.mode_count)?;
    let kind = mass_kind(&o.mass_kind)?;
    prepare_mass(
        execution,
        members,
        contributions,
        system,
        o.mass_source.as_ref().map(|s| &s.0),
        document,
    )?;
    cancel.check()?;
    let result = Modal::run_with_check(
        system,
        o.mode_count,
        kind,
        &o.directions,
        |n| checkpoint(cancel, progress, "modal", n + 4, total),
        || check_cancel(cancel),
    );
    cancel.check()?;
    let result = result?;
    added_modes(document, o.mode_count, result.modes.len())?;
    document["modes"] = json!(modes_json(system, &result)?);
    Ok(())
}

pub(crate) fn spectrum(context: MethodContext<'_>) -> Result<(), Failure> {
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
        modal,
        ..
    } = context;
    let Analysis::Spectrum {
        options: input::Object(o),
    } = &execution.analyses[0]
    else {
        return Err(invalid("Inconsistent analysis adapter"));
    };

    bounded_steps(o.mode_count)?;
    bounded_steps(o.mode_count.saturating_mul(o.directions.len()))?;
    let kind = mass_kind(&o.mass_kind)?;
    let options = spectrum::SpectrumOptions {
        mode_count: o.mode_count,
        mass_kind: kind,
        modal_combination: match o.modal_combination.as_str() {
            "srss" => spectrum::ModalCombination::Srss,
            "cqc" => spectrum::ModalCombination::Cqc,
            _ => return Err(invalid("modal_combination requires srss or cqc")),
        },
        directional_combination: match (o.directional_combination.as_str(), o.secondary_factor) {
            ("srss", None) => spectrum::DirectionalCombination::Srss,
            ("weightedSum", None) => spectrum::DirectionalCombination::WeightedSum,
            ("cqc3", None) => spectrum::DirectionalCombination::Cqc3,
            ("percentage", Some(secondary)) => {
                spectrum::DirectionalCombination::Percentage { secondary }
            }
            _ => {
                return Err(invalid(
                    "directional_combination requires srss, weightedSum, cqc3, or percentage; secondary_factor goes with percentage and only with it",
                ))
            }
        },
        directional_factors: o.directional_factors.clone(),
    };
    let tables = o
        .directions
        .iter()
        .map(|d| {
            d.0.spectra
                .iter()
                .map(|t| table(&t.0))
                .collect::<Result<Vec<_>, _>>()
        })
        .collect::<Result<Vec<_>, _>>()?;
    let directions: Vec<_> = o
        .directions
        .iter()
        .zip(&tables)
        .map(|(d, t)| spectrum::SpectrumDirection {
            direction: d.0.direction,
            spectra: t,
            residual_acceleration: d.0.residual_acceleration,
            minimum_base_shear: d.0.minimum_base_shear,
        })
        .collect();
    prepare_mass(
        execution,
        members,
        contributions,
        system,
        o.mass_source.as_ref().map(|s| &s.0),
        document,
    )?;
    cancel.check()?;
    let mut completed = 3;
    let result = spectrum::Spectrum::run_with_check(
        system,
        &directions,
        &options,
        |stage, _| {
            completed += 1;
            checkpoint(cancel, progress, stage, completed, total)
        },
        || check_cancel(cancel),
    );
    cancel.check()?;
    let result = result?;
    let count = result.modal.modes.len();
    bounded_steps(count.saturating_mul(o.directions.len()))?;
    added_modes(document, o.mode_count, count)?;
    let mut modes = modes_json(system, &result.modal)?;
    for (n, mode) in modes.iter_mut().enumerate() {
        mode["spectrum_responses"] = json!(result.directions.iter().map(|d| {
            let m = &d.modes[n];
            Ok(json!({"direction":d.unit_direction,"damping":m.damping,
                "spectral_acceleration":m.spectral_acceleration,"modal_displacement":m.modal_displacement,
                "equivalent_forces":m.equivalent_forces,"nodes":nodes(system,&m.response.global_displacements,&m.response.reactions,true)?,"base_shear":m.response.base_shear}))
        }).collect::<Result<Vec<Value>, Failure>>()?);
    }
    document["modes"] = json!(modes);
    let surfaces = crate::shells::views_with(shells, shells.iter().map(|_| &[][..]));
    let torsions = torsions(o)?;
    let refined = crate::load_envelopes::places(execution).is_some()
        || !crate::concrete_members::places(execution).is_empty();
    let mut crests = BTreeMap::new();
    let (states, recovered) = loop {
        let states = super::static_state::solve(
            &super::spectrum_combinations::terms(execution, o)?,
            system,
            (members, &crests),
            (shells, cuts),
            execution,
            cancel,
        )?;
        let mut views: Vec<_> = members.iter().map(unloaded_view).collect();
        // The earthquake is read at the sections of the static loads.
        if let Some(state) = states.first() {
            views = state.at_sections(&views);
        }
        let recovered = result.recover(system, &views, &surfaces, cuts, &torsions, &mut || {
            check_cancel(cancel)
        });
        cancel.check()?;
        let recovered = recovered?;
        if let (Some(all), true, true) = (recovered.envelopes.last(), refined, crests.is_empty()) {
            // The earthquake moves the greatest moments of the loads: read them where they are.
            crests = super::spectrum_combinations::crests(o, &states, all, members, cuts)?;
            if !crests.is_empty() {
                continue;
            }
        }
        break (states, recovered);
    };
    let directions = result.directions.iter().zip(&o.directional_factors);
    let directions = directions
        .map(|(d, factor)| {
            (
                json!(d.unit_direction),
                json!(factor),
                d.combined.base_shear,
            )
        })
        .chain([(Value::Null, Value::Null, result.combined.base_shear)]);
    let mut envelopes: Vec<_> = recovered
        .envelopes
        .iter()
        .zip(directions)
        .map(|(envelope, (direction, factor, base_shear))| {
            let mut object = envelope_json(envelope);
            object["direction"] = direction;
            object["factor"] = factor;
            object["base_shear"] = json!(base_shear);
            object
        })
        .collect();
    for ((envelope, result), input) in envelopes
        .iter_mut()
        .zip(&result.directions)
        .zip(&o.directions)
    {
        if input.0.minimum_base_shear > 0.0 {
            envelope["scale"] = json!(result.scale);
        }
        if let (Some(r), true) = (&result.residual, input.0.residual_acceleration > 0.0) {
            envelope["residual"] = json!({
                "nodes": nodes(system, &r.global_displacements, &r.reactions, true)?,
                "base_shear": r.base_shear,
            });
        }
    }
    for (object, envelope) in envelopes.iter_mut().zip(&recovered.envelopes) {
        if !envelope.torsion.is_empty() {
            let rows = execution.stories.stories.iter().zip(&envelope.torsion);
            object["accidental_torsion"] = rows
                .map(|(s, t)| {
                    json!({"id": s.id, "force": t.force, "torsion": t.torsion,
                        "amplification": t.amplification})
                })
                .collect();
        }
    }
    document["envelopes"] = json!(envelopes);
    if let (Some(all), false) = (recovered.envelopes.last(), o.combinations.is_empty()) {
        document["seismic_combinations"] =
            super::spectrum_combinations::results(o, &states, all, cuts)?;
        cancel.check()?;
        *modal = super::masonry_design::Modal::new(execution, recovered)?;
    }
    document["combinations"] = super::spectrum_combinations::still(execution, o, &states);
    Ok(())
}

/// One per direction, or none if no direction has an eccentricity.
fn torsions(o: &crate::analysis_input::Spectrum) -> Result<Vec<AccidentalTorsion>, Failure> {
    let mut found = Vec::with_capacity(o.directions.len());
    for input::Object(d) in &o.directions {
        if d.eccentricity == 0.0 && d.torsion_amplification.is_some() {
            return Err(invalid("torsion_amplification needs an eccentricity"));
        }
        found.push(AccidentalTorsion {
            eccentricity: d.eccentricity,
            amplification: d.torsion_amplification.as_ref().map(|r| r.0.rule()),
        });
    }
    Ok(found)
}

/// Nodes, members, shells, stories, and strips as in a case, with what only an envelope has.
fn envelope_json(envelope: &spectrum::SpectrumEnvelope) -> Value {
    let mut object = case_json(&envelope.results);
    if let Some(fields) = object.as_object_mut() {
        fields.remove("case");
    }
    object["base_force"] = json!(envelope.base_force);
    super::spectrum_combinations::add_concurrent(&mut object, &envelope.concurrent);
    object
}

/// The cases `maximum` and `minimum` have the extremes in time, and `peak1`, `peak2`… the
/// instant of the greatest base shear along each motion. `time_history` has the histories.
pub(crate) fn time_history(context: MethodContext<'_>) -> Result<(), Failure> {
    if let Analysis::TimeHistory { options } = &context.execution.analyses[0] {
        if options.0.extended() {
            return super::vibration::time_history::execute(context);
        }
    }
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
    reject_combinations(execution)?;
    let Analysis::TimeHistory {
        options: input::Object(o),
    } = &execution.analyses[0]
    else {
        return Err(invalid("Inconsistent analysis adapter"));
    };
    let mode_count = crate::vibration::mode_count(o.mode_count)?;
    let options = time_history::TimeHistoryOptions {
        mode_count,
        mass_kind: mass_kind(&o.mass_kind)?,
        damping: o.damping.unwrap_or(0.0),
        time_step: o.time_step,
    };
    for &id in &o.history_nodes {
        system.dof_map().coordinates(NodeId(id))?;
    }
    for &id in &o.history_members {
        if !members.iter().any(|m| m.id == MemberId(id)) {
            let mut error =
                EngineError::new("ENG-E-0003", "history_members: a member does not exist.");
            error.entities.push(EntityRef::Member(MemberId(id)));
            return Err(error.into());
        }
    }
    let terms = super::static_state::terms(execution, &o.static_loads)?;
    let motions: Vec<_> = o
        .motions
        .iter()
        .map(|m| time_history::GroundMotion {
            direction: m.0.direction,
            accelerations: &m.0.accelerations,
        })
        .collect();
    let source = o.mass_source.as_ref().map(|s| &s.0);
    prepare_mass(execution, members, contributions, system, source, document)?;
    cancel.check()?;
    let states = super::static_state::solve(
        &[terms],
        system,
        (members, &BTreeMap::new()),
        (shells, cuts),
        execution,
        cancel,
    )?;
    let mut check = || check_cancel(cancel);
    let result = TimeHistory::run_with_check(system, &motions, &options, &mut check);
    cancel.check()?;
    let result = result?;
    added_modes(document, mode_count, result.periods.len())?;
    step(cancel, progress, "timeHistory", 4, total)?;
    // The ground moves; loads and temperature are in the static state.
    let views: Vec<_> = members.iter().map(unloaded_view).collect();
    let surfaces = crate::shells::views_with(shells, shells.iter().map(|_| &[][..]));
    let recovery = result.recover(system, &views, &surfaces, cuts, states.first(), &mut check);
    cancel.check()?;
    let recovery = recovery?;
    let extremes = recovery.extremes(&mut check);
    cancel.check()?;
    let mut cases: Vec<_> = extremes?.iter().map(case_json).collect();
    let mut peaks = Vec::with_capacity(motions.len());
    for (i, step) in recovery.peak_steps()?.into_iter().enumerate() {
        let name = format!("peak{}", i + 1);
        cases.push(case_json(&recovery.at(&name, step)?));
        peaks.push(json!({"case": name, "time": step as f64 * o.time_step}));
    }
    document["cases"] = Value::Array(cases);
    let mut histories = Vec::with_capacity(o.history_nodes.len());
    for &id in &o.history_nodes {
        cancel.check()?;
        let displacements = recovery.displacements(NodeId(id))?;
        let accelerations = result.accelerations(system, NodeId(id))?;
        let parts = recovery.parts(NodeId(id))?;
        histories.push(with_arrays(
            json!({"id": id, "parts": {
                "modes": parts.modes, "rest": parts.rest, "constant": parts.constant,
            }}),
            [
                ("displacements", rows(displacements)),
                ("accelerations", rows(accelerations)),
            ],
        ));
    }
    let mut actions = Vec::with_capacity(o.history_members.len());
    for &id in &o.history_members {
        cancel.check()?;
        let forces = recovery.end_forces(MemberId(id))?;
        let forces = forces.into_iter().map(Value::from).collect();
        actions.push(with_arrays(
            json!({"id": id}),
            [("end_forces_local", forces)],
        ));
    }
    document["time_history"] = with_arrays(
        json!({"time_step": o.time_step, "periods": result.periods,
            "mass_fractions": result.modal_mass_fractions}),
        [
            ("base_shear", rows(recovery.base_shear()?)),
            ("peaks", peaks),
            ("nodes", histories),
            ("members", actions),
        ],
    );
    step(cancel, progress, "recovery", 5, total)
}

pub(super) fn rows<const N: usize>(values: Vec<[f64; N]>) -> Vec<Value> {
    values.into_iter().map(|row| row.to_vec().into()).collect()
}

pub(super) fn table(t: &Table) -> Result<spectrum::TabulatedSpectrum, Failure> {
    Ok(spectrum::TabulatedSpectrum::new(
        &t.pairs.iter().map(|p| (p[0], p[1])).collect::<Vec<_>>(),
        match t.units.as_str() {
            "periodSecondsAccelerationMetersPerSecondSquared" => {
                spectrum::SpectrumUnits::PeriodSecondsAccelerationMetersPerSecondSquared
            }
            "frequencyHertzAccelerationMetersPerSecondSquared" => {
                spectrum::SpectrumUnits::FrequencyHertzAccelerationMetersPerSecondSquared
            }
            _ => return Err(invalid("Invalid SI spectral units")),
        },
        t.damping,
        match t.interpolation.as_str() {
            "linear" => spectrum::Interpolation::Linear,
            "logLog" => spectrum::Interpolation::LogLog,
            _ => return Err(invalid("Invalid interpolation")),
        },
        match t.extrapolation.as_str() {
            "error" => spectrum::Extrapolation::Error,
            "plateau" => spectrum::Extrapolation::Plateau,
            _ => return Err(invalid("Invalid extrapolation")),
        },
    )?)
}
fn without(joints: &BTreeSet<NodeId>, mut nodes: Vec<Value>) -> Vec<Value> {
    if !joints.is_empty() {
        nodes.retain(|n| {
            let id = n["id"].as_u64().and_then(|id| u32::try_from(id).ok());
            id.is_none_or(|id| !joints.contains(&NodeId(id)))
        });
    }
    nodes
}
fn nodes(
    system: &LinearSystem<Backend>,
    global: &[f64],
    reactions: &[engine_assembly::Reaction],
    perturbation: bool,
) -> Result<Vec<Value>, Failure> {
    if global.len() != system.dof_map().len() {
        return Err(EngineError::new("ENG-E-0012", "Invalid global size").into());
    }
    let mut by_node = BTreeMap::new();
    for (i, &value) in global.iter().enumerate() {
        let (node, dof) = system.dof_map().label(DofIndex(i as u32))?;
        let entry = by_node
            .entry(node)
            .or_insert(([0.0; 6], [None; 6], [0.0; 6]));
        entry.0[dof.index()] = value;
        entry.1[dof.index()] =
            system.constraints().prescribed_values()[i].map(|v| if perturbation { 0.0 } else { v });
    }
    for r in reactions {
        let entry = by_node
            .get_mut(&r.node)
            .ok_or_else(|| EngineError::new("ENG-E-0012", "Missing reaction node"))?;
        entry.2[r.dof.index()] = r.value;
    }
    Ok(by_node.into_iter().map(|(id,(u,p,r))| json!({"id":id.0,"displacements":u,"prescribed_displacements":p,"reactions":r})).collect())
}
fn modes_json(
    system: &LinearSystem<Backend>,
    result: &engine_analysis::modal::ModalResults,
) -> Result<Vec<Value>, Failure> {
    result.modes.iter().enumerate().map(|(index,m)| Ok(json!({"mode":index+1,
        "eigenvalue":m.eigenvalue,"angular_frequency":m.angular_frequency,"frequency_hz":m.frequency_hz,"period":m.period,
        "normalization":"mass","shape":nodes(system,&m.global_shape,&[],true)?,
        "participation":m.participation.iter().zip(&result.directions).map(|(p,d)| json!({"direction":d.direction,
            "total_mass":d.total_mass,"free_mass":d.free_mass,"factor":p.factor,"effective_mass":p.effective_mass,
            "cumulative_effective_mass":p.cumulative_effective_mass,"mass_fraction":p.mass_fraction,"cumulative_mass_fraction":p.cumulative_mass_fraction})).collect::<Vec<_>>(),
        "spectrum_responses":[]}))).collect()
}
