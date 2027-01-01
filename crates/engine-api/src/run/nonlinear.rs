//! Boundary control by steps; Newton and the laws retain their algorithms.
use super::concrete_members::slabs::punching::Watch;
use super::*;
use crate::{analysis_input::Analysis, input::Object, shells::Built};
use engine_analysis::newton::{NewtonElement, NewtonSystem, StaticNewton};
use engine_analysis::results::SurfaceResult;
use engine_contracts::SurfaceElement;
use engine_core::{Dof, DofIndex, EResult};

pub(crate) fn budget(e: &input::Execution) -> usize {
    match e.analyses.first() {
        Some(Analysis::Nonlinear { options: Object(o) }) => o.load_factors.len() + 4,
        _ => 4,
    }
}
pub(crate) fn execute(context: MethodContext<'_>) -> Result<(), Failure> {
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
    let Some(Analysis::Nonlinear { options: Object(o) }) = e.analyses.first() else {
        return Err(EngineError::new("ENG-E-0012", "Inconsistent Newton dispatch.").into());
    };
    let mut options = o.options()?;
    // Contact, like cracks, can take away most of the stiffness at once.
    options.shorten = !e.fibers.is_empty()
        || !e.hinges.is_empty()
        || !e.isolators.is_empty()
        || crate::member_beds::lifts(e)
        || shells.iter().any(Built::sudden);
    let mut system = system(e, members, shells, contributions, cancel)?;
    // The ground under shells has no history to publish.
    let histories = members.iter().filter(|m| m.variable).count();
    let mut watch = Watch::new(e)?;
    let mut steps = Vec::new();
    document["convergence"] = json!({"method": "nonlinearStatic", "case": o.case, "status": "ok",
        "accepted_factor": null, "tolerance": o.tolerance, "max_iterations": o.max_iterations,
        "force_scale": options.force_scale, "displacement_tolerance": options.displacement_tolerance, "energy_tolerance": options.energy_tolerance,
        "displacement_scale": options.displacement_scale, "energy_scale": options.energy_scale, "steps": []});
    // Validates all λF products before the first accepted step, as run does
    // over the complete list; splitting only adds checkpoints.
    for &factor in &o.load_factors {
        cancel.check()?;
        system
            .linear_system()
            .global_force(&CaseRef(o.case.clone()), factor)?;
    }
    for (index, &factor) in o.load_factors.iter().enumerate() {
        cancel.check()?;
        let result = StaticNewton::run_with(
            &mut system,
            &CaseRef(o.case.clone()),
            &[factor],
            options,
            || {
                cancel.check().map_err(|_| {
                    EngineError::new("ENG-E-0012", "Cancellation requested by the facade")
                })
            },
        );
        cancel.check()?;
        let result = match result {
            Ok(result) => result,
            Err(error) => {
                if error.code == "ENG-E-0006" {
                    document["convergence"]["status"] = json!("unstable");
                    document["convergence"]["failed_factor"] = json!(factor);
                }
                return Err(error.into());
            }
        };
        let report = result
            .steps
            .first()
            .ok_or_else(|| EngineError::new("ENG-E-0012", "Newton has no step report."))?;
        let response = if report.converged {
            let factor = result
                .accepted_factor
                .ok_or_else(|| EngineError::new("ENG-E-0012", "Newton has no accepted factor."))?;
            snapshot(
                &system,
                (members, shells, cuts),
                e,
                &Accepted {
                    case: &o.case,
                    factor,
                    loads: &[(case_index(e, &o.case)?, factor)],
                    forces: &[],
                    free_displacements: &result.free_displacements,
                    element_states: &result.element_states,
                },
            )?
        } else {
            Value::Null
        };
        if let (Some(watch), true) = (&mut watch, report.converged) {
            watch.look(&response, "load_factor", factor, json!({}))?;
        }
        steps.push(json!({"load_factor": report.load_factor, "iterations": report.iterations, "converged": report.converged,
            "force_norm": report.force_norm, "displacement_norm": report.displacement_norm, "energy_norm": report.energy_norm,
            "relative_force_norm": report.relative_force_norm, "relative_displacement_norm": report.relative_displacement_norm,
            "relative_energy_norm": report.relative_energy_norm, "results": response, "element_states": if report.converged { Some(&result.element_states[..histories]) } else { None }}));
        document["convergence"]["status"] = json!(if report.converged {
            "ok"
        } else {
            "notConverged"
        });
        document["convergence"]["accepted_factor"] = json!(result.accepted_factor);
        document["convergence"]["steps"] = json!(steps);
        step(cancel, progress, "newtonStep", index + 4, total)?;
        if !report.converged {
            return Err(EngineError::new(
                "ENG-E-0007",
                "Newton: step did not converge; subsequent steps are not attempted.",
            )
            .into());
        }
        document["cases"] = json!([steps
            .last()
            .and_then(|s| s.get("results"))
            .cloned()
            .ok_or_else(|| EngineError::new("ENG-E-0012", "Newton step has no results."))?]);
    }
    Watch::finish(watch, document);
    Ok(())
}

/// Linear contributions and, apart, the variable members in their order.
pub(super) fn system(
    e: &input::Execution,
    members: &[Member],
    shells: &[Built],
    contributions: &[ElementContribution],
    cancel: &CancelToken,
) -> Result<NewtonSystem<Backend>, Failure> {
    join(
        linear(e, members, contributions)?,
        e,
        members,
        shells,
        cancel,
    )
}

/// Everything but the variable elements.
pub(super) fn linear(
    e: &input::Execution,
    members: &[Member],
    contributions: &[ElementContribution],
) -> Result<LinearSystem<Backend>, Failure> {
    // As `run` does for the linear system: a heated truss pushes its nodes.
    let model = temperature::model_for_system(&e.model, members, &e.temperature)?;
    Ok(linear_system(e, &model, contributions)?)
}

/// Adds the variable elements to the rest: the members and then the parts of the shells.
pub(super) fn join(
    linear: LinearSystem<Backend>,
    e: &input::Execution,
    members: &[Member],
    shells: &[Built],
    cancel: &CancelToken,
) -> Result<NewtonSystem<Backend>, Failure> {
    let map = linear.dof_map();
    let mut elements = Vec::new();
    for m in members.iter().filter(|m| m.variable) {
        cancel.check()?;
        let (coords, location) = place(map, m)?;
        let ctx = ElementCtx {
            dim: m.dim,
            coords: &coords,
            params: &m.params,
        };
        let cases = e.model.cases.iter().zip(&m.loads);
        let loads = cases.map(|(case, loads)| (CaseRef(case.name.clone()), loads.clone()));
        elements.push(
            NewtonElement::shared(m.element.clone(), location, &ctx)?.with_loads(loads.collect()),
        );
    }
    for shell in shells {
        for part in shell.variable_parts() {
            let location = shell.location(map)?;
            let element = shell.with_ctx(|ctx| NewtonElement::shared(part, location, ctx))?;
            let cases = e.model.cases.iter().enumerate();
            let loads = cases.map(|(i, c)| (CaseRef(c.name.clone()), shell.loads(i).to_vec()));
            elements.push(element.with_loads(loads.collect()));
        }
    }
    Ok(NewtonSystem::new(linear, elements)?)
}

/// Linear system with every variable member as stiff as at rest, or as in `held`, and the mass
/// of `source` or of the model.
pub(super) fn at_rest(
    e: &input::Execution,
    members: &[Member],
    shells: &[Built],
    contributions: &[ElementContribution],
    source: Option<&crate::analysis_input::MassSource>,
    held: Option<Vec<ElementContribution>>,
    document: &mut Value,
) -> Result<LinearSystem<Backend>, Failure> {
    let map = DofMap::new(&e.model.nodes)?;
    let mut all = contributions.to_vec();
    if let Some(held) = held {
        all.extend(held);
    } else {
        for m in members.iter().filter(|m| m.variable) {
            all.push(at_rest_member(&map, m)?);
        }
        for shell in shells {
            for part in shell.variable_parts() {
                all.push(at_rest_part(&map, shell, part.as_ref())?);
            }
        }
    }
    let mut system = linear_system(e, &e.model, &all)?;
    advanced::prepare_mass(e, members, &all, &mut system, source, document)?;
    Ok(system)
}

/// Stiffness at rest of every member, variable or not, and then of every shell.
pub(super) fn rest_elements(
    e: &input::Execution,
    members: &[Member],
    shells: &[Built],
) -> EResult<Vec<ElementContribution>> {
    let map = DofMap::new(&e.model.nodes)?;
    let members = members.iter().map(|m| at_rest_member(&map, m));
    // With concrete that cracks, `element` is the slab without cracks.
    let shells = shells.iter().map(|s| at_rest_part(&map, s, s.element()));
    members.chain(shells).collect()
}

fn at_rest_member(map: &DofMap, m: &Member) -> EResult<ElementContribution> {
    let (coords, location) = place(map, m)?;
    let ctx = ElementCtx {
        dim: m.dim,
        coords: &coords,
        params: &m.params,
    };
    let still = vec![0.0; location.len()];
    let state = m.element.initial_state();
    let response = m.element.respond(&ctx, &still, &state)?;
    Ok(resting(location, response.tangent))
}

fn at_rest_part(map: &DofMap, shell: &Built, part: &dyn Element) -> EResult<ElementContribution> {
    let location = shell.location(map)?;
    let still = vec![0.0; location.len()];
    let state = part.initial_state();
    let response = shell.with_ctx(|ctx| part.respond(ctx, &still, &state))?;
    Ok(resting(location, response.tangent))
}

pub(super) fn resting(
    location: Vec<DofIndex>,
    stiffness: engine_linalg::DMat,
) -> ElementContribution {
    ElementContribution {
        location,
        stiffness,
        mass_lumped: None,
        mass_consistent: None,
        geometric: None,
        loads: vec![],
    }
}

/// Coordinates and global indices of a member.
pub(super) fn place(map: &DofMap, m: &Member) -> EResult<(Vec<[f64; 3]>, Vec<DofIndex>)> {
    let mut coords = Vec::new();
    let mut location = Vec::new();
    for &id in &m.nodes {
        coords.push(map.coordinates(id)?);
        for &dof in m.element.dofs_per_node() {
            location.push(map.global_index(id, dof)?);
        }
    }
    Ok((coords, location))
}

pub(super) fn case_index(e: &input::Execution, name: &str) -> EResult<usize> {
    let mut cases = e.model.cases.iter();
    cases
        .position(|c| c.name == name)
        .ok_or_else(|| EngineError::new("ENG-E-0003", "Missing Newton case."))
}

/// Equilibrium state and the cases, by position, with the factors that balance it.
pub(super) struct Accepted<'a> {
    pub case: &'a str,
    pub factor: f64,
    pub loads: &'a [(usize, f64)],
    /// Nodal forces by global index beside those of the cases; empty without them.
    pub forces: &'a [f64],
    pub free_displacements: &'a [f64],
    pub element_states: &'a [Vec<f64>],
}

pub(super) fn snapshot(
    system: &NewtonSystem<Backend>,
    (members, shells, cuts): (&[Member], &[Built], &Cuts),
    e: &input::Execution,
    accepted: &Accepted<'_>,
) -> Result<Value, Failure> {
    let linear = system.linear_system();
    let map = linear.dof_map();
    let mut internal = linear.global_internal_force(accepted.free_displacements)?;
    let displacements = linear.constraints().expand(accepted.free_displacements)?;
    let mut force = vec![0.0; map.len()];
    for &(case, factor) in accepted.loads {
        let case = CaseRef(e.model.cases[case].name.clone());
        for (sum, value) in force.iter_mut().zip(linear.global_force(&case, factor)?) {
            *sum += value;
        }
    }
    for (sum, value) in force.iter_mut().zip(accepted.forces) {
        *sum += value;
    }
    let mut read = cuts.start(|node| {
        let mut values = [0.0; 6];
        for dof in crate::areas::FORCES {
            // A node only has the components of its dimension.
            if let Ok(index) = map.global_index(node, dof) {
                values[dof.index()] = displacements[index.0 as usize];
            }
        }
        Some(values)
    })?;
    let mut states = accepted.element_states.iter();
    let mut recovered = Vec::new();
    for m in members {
        let state: &[f64] = if m.variable {
            states
                .next()
                .ok_or_else(|| EngineError::new("ENG-E-0012", "Missing Newton history."))?
        } else {
            &[]
        };
        let (coords, location) = place(map, m)?;
        let u: Vec<_> = location
            .iter()
            .map(|i| displacements[i.0 as usize])
            .collect();
        let ctx = ElementCtx {
            dim: m.dim,
            coords: &coords,
            params: &m.params,
        };
        let mut loads = Vec::new();
        let heated = super::temperature::recovery_bar(m, accepted.loads)?;
        for &(case, factor) in accepted.loads {
            for load in &m.loads[case] {
                loads.push(load.scaled(factor)?);
            }
        }
        let element: &dyn Element = match &heated {
            Some(bar) => bar,
            None => m.element.as_ref(),
        };
        let end_forces = if m.variable {
            let (response, _) = m.element.respond_loaded(&ctx, &u, state, &loads, &[])?;
            engine_assembly::assemble::assemble_vector(
                &mut internal,
                &location,
                &response.internal_force,
            )?;
            response.internal_force
        } else {
            element.respond(&ctx, &u, &[])?.internal_force
        };
        let mut applied = loads
            .iter()
            .map(|load| element.load_vector(&ctx, load))
            .collect::<EResult<Vec<_>>>()?;
        applied.extend(element.initial_loads(&ctx)?);
        cuts.add(
            &mut read,
            m.id,
            element.dofs_per_node(),
            &end_forces,
            &applied,
        )?;
        if cuts.splits(m.id) {
            cuts.add_loads(&mut read, m.id, &element.span(&ctx)?, [0.0; 3], &loads)?;
        }
        let mut stations =
            engine_analysis::results::critical_stations(element, &ctx, &u, state, &loads)?;
        stations.extend(engine_analysis::results::DEFAULT_STATIONS);
        stations.extend(m.stations.iter().flatten());
        stations.sort_by(f64::total_cmp);
        stations.dedup();
        let out = element.recover(&ctx, &u, state, &loads, &stations)?;
        let fields = ["N", "Vy", "Vz", "T", "My", "Mz"];
        let mut extremes = Vec::new();
        for (field, name) in fields.iter().enumerate() {
            let mut min = (f64::INFINITY, 0.0);
            let mut max = (f64::NEG_INFINITY, 0.0);
            for s in &out.stations {
                let v = s.forces_local[field];
                if v < min.0 {
                    min = (v, s.position);
                }
                if v > max.0 {
                    max = (v, s.position);
                }
            }
            extremes.push(json!({"field": name, "min": {"value": min.0, "at_station": min.1}, "max": {"value": max.0, "at_station": max.1}}));
        }
        // `json!` would copy the lists again, and a history has thousands of these.
        let stations = out.stations.iter();
        let stations = stations
            .map(|s| json!({"position": s.position, "forces_local": s.forces_local}))
            .collect();
        let mut result = with_arrays(
            json!({"id": m.id.0, "end_forces_local": out.end_forces_local}),
            [("stations", stations), ("extremes", extremes)],
        );
        let sections = element.section_states(&ctx, &u, state, &loads)?;
        if !sections.is_empty() {
            result["sections"] = sections_json(e, m.id, sections);
        }
        let hinges = element.hinge_states(&ctx, &u, state, &loads)?;
        if !hinges.is_empty() {
            let rows = hinges.iter().map(|h| {
                json!({"position": h.position, "plastic_rotation": h.plastic_rotation,
                    "traveled": h.traveled, "axial_force": h.axial_force, "moment": h.moment,
                    "usage": h.usage})
            });
            result["hinges"] = rows.collect();
        }
        if let Some(state) = element.isolator_state(&ctx, &u, state)? {
            result["isolator"] = json!({"displacement": state.displacement, "force": state.force,
                "axial_force": state.axial_force, "elongation": state.elongation});
        }
        recovered.push(result);
    }
    recovered.sort_by_key(|m| m["id"].as_u64());
    let mut surfaces = Vec::with_capacity(shells.len());
    let mut reactions = BTreeMap::new();
    let mut strains = BTreeMap::new();
    for shell in shells {
        let location = shell.location(map)?;
        let u: Vec<_> = location
            .iter()
            .map(|i| displacements[i.0 as usize])
            .collect();
        let mut loads = Vec::new();
        for &(case, factor) in accepted.loads {
            for load in shell.loads(case) {
                loads.push(load.scaled(factor)?);
            }
        }
        let element = shell.element();
        let mut history = || states.next().map_or(&[][..], Vec::as_slice);
        if shell.loose().is_some() {
            history();
        }
        let own = shell.own().map(|own| (own, history()));
        let points = shell.with_ctx(|ctx| {
            let mut forces = match own {
                Some((own, state)) => {
                    let (response, _) =
                        own.element().respond_loaded(ctx, &u, state, &loads, &[])?;
                    let forces = response.internal_force;
                    engine_assembly::assemble::assemble_vector(&mut internal, &location, &forces)?;
                    let ground = element.ground_stiffness(ctx)?;
                    let rows = ground.values().chunks_exact(u.len());
                    let ground =
                        rows.map(|row| row.iter().zip(&u).map(|(k, u)| k * u).sum::<f64>());
                    forces.iter().zip(ground).map(|(a, b)| a + b).collect()
                }
                None => element.respond(ctx, &u, &[])?.internal_force,
            };
            if let Some(bed) = shell.loose() {
                let own = bed.respond(ctx, &u, &[])?.internal_force;
                engine_assembly::assemble::assemble_vector(&mut internal, &location, &own)?;
                for (sum, force) in forces.iter_mut().zip(own) {
                    *sum += force;
                }
                reactions.insert(shell.id().0, (shell, bed.reaction(ctx, &u)?));
            }
            let applied = loads
                .iter()
                .map(|load| element.load_vector(ctx, load))
                .collect::<EResult<Vec<_>>>()?;
            let dofs = element.dofs_per_node();
            cuts.add(&mut read, shell.id(), dofs, &forces, &applied)?;
            if cuts.splits(shell.id()) {
                let normal = element.axes(ctx)?[2];
                cuts.add_loads(&mut read, shell.id(), ctx.coords, normal, &loads)?;
            }
            match own {
                Some((own, state)) => {
                    if let Some(found) = own.strains(ctx, &u, state, &loads)? {
                        strains.insert(shell.id().0, found);
                    }
                    own.recover(ctx, &u, state, &loads)
                }
                None => element.recover_loaded_surface(ctx, &u, &loads),
            }
        })?;
        surfaces.push(SurfaceResult {
            id: shell.id(),
            points,
        });
    }
    surfaces.sort_by_key(|s| s.id);
    cuts.edges.correct(&mut surfaces)?;
    let mut left: Vec<_> = internal.iter().zip(&force).map(|(i, f)| i - f).collect();
    // The nodes of a rigid floor bring their forces to its master, which may have supports.
    let floors = if linear.constraints().links().is_empty() {
        linear.constraints().diaphragms()
    } else {
        left = linear.constraints().carry(&left)?;
        cuts.add_links(&mut read, map, &linear.link_forces(&left)?)?;
        &[]
    };
    for floor in floors {
        let index = |node, dof| Ok::<_, EngineError>(map.global_index(node, dof)?.0 as usize);
        let origin = map.coordinates(floor.master)?;
        let [x, y, turn] = [Dof::Ux, Dof::Uy, Dof::Rz].map(|dof| index(floor.master, dof));
        let (x, y, turn) = (x?, y?, turn?);
        for &node in &floor.slaves {
            let at = map.coordinates(node)?;
            let [fx, fy, mz] = [Dof::Ux, Dof::Uy, Dof::Rz].map(|dof| index(node, dof));
            let [fx, fy, mz] = [left[fx?], left[fy?], left[mz?]];
            left[x] += fx;
            left[y] += fy;
            left[turn] += mz + (at[0] - origin[0]) * fy - (at[1] - origin[1]) * fx;
        }
    }
    let mut nodes = BTreeMap::new();
    for index in 0..map.len() {
        let (id, dof) = map.label(DofIndex(index as u32))?;
        let n = nodes.entry(id).or_insert(([0.0; 6], [None; 6], [0.0; 6]));
        n.0[dof.index()] = displacements[index];
        n.1[dof.index()] = linear.constraints().prescribed_values()[index];
        if n.1[dof.index()].is_some() {
            let reaction = left[index];
            if !reaction.is_finite() {
                return Err(EngineError::new("ENG-E-0008", "Non-finite Newton reaction.").into());
            }
            n.2[dof.index()] = reaction;
        }
    }
    let nodes = nodes.into_iter().map(|(id, (u, p, r))| json!({"id": id.0, "displacements": u, "prescribed_displacements": p, "reactions": r}));
    let mut object = with_arrays(
        json!({"case": accepted.case, "factor": accepted.factor}),
        [("members", recovered), ("nodes", nodes.collect())],
    );
    if !surfaces.is_empty() {
        object["shells"] = crate::shells::results(&surfaces);
        let rows = object["shells"].as_array_mut().into_iter().flatten();
        for (row, surface) in rows.zip(&surfaces) {
            if let Some(found) = strains.get(&surface.id.0) {
                row["strains"] = shell_strains(e, surface.id.0, found);
            }
        }
    }
    let contacts = crate::member_beds::press(e, &mut read.beds, |node| {
        let mut values = [0.0; 6];
        for dof in crate::areas::FORCES {
            if let Ok(index) = map.global_index(node, dof) {
                values[dof.index()] = displacements[index.0 as usize];
            }
        }
        values
    })?;
    crate::member_beds::add(&mut object, &read.beds);
    crate::member_beds::add_contacts(&mut object, &contacts);
    if !e.shell_beds.is_empty() {
        object["ground"] = crate::shell_beds::mixed_results(e, read.beds, &reactions);
    }
    add_cuts(&mut object, &read.stories, &read.strips);
    Ok(object)
}

/// Strains of the concrete and of each layer of bars, by the name of its law.
fn shell_strains(
    e: &input::Execution,
    id: u32,
    found: &engine_elements_shell::reinforced::Strains,
) -> Value {
    let shell = e.shells.iter().find(|s| s.id == id);
    let section = shell.and_then(|s| s.section.as_ref());
    let section = section.and_then(|id| e.shell_sections.iter().find(|s| s.id == *id));
    let bars = section.and_then(|s| s.reinforced.as_ref());
    let names = bars.map_or(&[][..], |r| r.0.bars.as_slice()).iter();
    let names = std::iter::once("concrete").chain(names.map(|b| b.0.law.as_str()));
    let ranges = std::iter::once(&found.concrete).chain(&found.bars);
    let rows = names.zip(ranges);
    rows.map(|(law, [min, max])| json!({"law": law, "min": min, "max": max}))
        .collect()
}

fn sections_json(
    e: &input::Execution,
    id: engine_core::MemberId,
    sections: Vec<engine_contracts::SectionState>,
) -> Value {
    let member = e.model.members.iter().find(|m| m.id == id);
    let fibers = member.and_then(|m| e.fibers.get(&m.section));
    let laws = fibers.map_or_else(Vec::new, |f| f.laws());
    let row = |s: engine_contracts::SectionState| {
        let written = fibers.is_some_and(|f| f.law_strains);
        let strains = laws.iter().zip(s.strains.iter().zip(&s.written));
        let strains = strains.map(|(law, ([min, max], [law_min, law_max]))| {
            let mut row = json!({"law": law, "min": min, "max": max});
            if written {
                (row["law_min"], row["law_max"]) = (json!(law_min), json!(law_max));
            }
            row
        });
        let mut row = json!({"position": s.position, "axial_strain": s.axial_strain,
            "curvature": s.curvature, "axial_force": s.axial_force, "moment": s.moment,
            "strains": strains.collect::<Vec<_>>()});
        if let Some([curvature, moment]) = s.about_y {
            row["curvature_y"] = json!(curvature);
            row["moment_y"] = json!(moment);
        }
        row
    };
    sections.into_iter().map(row).collect()
}
