//! `stagedConstruction`: the structure through its stages, and the combinations of each one.
use super::advanced::check_cancel;
use super::*;
use crate::staged::Options;
use engine_analysis::stages::{self, Body, Job, Part};
use engine_contracts::MemberLoad;
use std::collections::BTreeSet;

pub(crate) fn budget(execution: &input::Execution) -> usize {
    match execution.analyses.first() {
        Some(Analysis::Staged { options }) => options.0.stages.len() + 5,
        _ => 5,
    }
}

pub(crate) fn execute(context: MethodContext<'_>) -> Result<(), Failure> {
    let MethodContext {
        execution,
        members,
        shells,
        cuts,
        cancel,
        progress,
        document,
        total,
        ..
    } = context;
    let Analysis::Staged {
        options: input::Object(o),
    } = &execution.analyses[0]
    else {
        return Err(ApiError::InvalidInput("Inconsistent analysis adapter".into()).into());
    };
    let model = divide::with_joints(&execution.model, members);
    let ageing = o.ageing()?;
    let material =
        |id: engine_core::MemberId| o.materials.iter().position(|m| m.0.parts.contains(&id.0));
    // A bar takes its temperature as the strain that a frame has among its loads.
    let member_loads: Vec<Vec<Vec<MemberLoad>>> = members.iter().map(with_temperature).collect();
    let cases = 0..model.cases.len();
    let shell_loads: Vec<Vec<_>> = shells
        .iter()
        .map(|s| cases.clone().map(|case| s.loads(case).to_vec()).collect())
        .collect();
    let bare = ElementParams::default();
    let mut parts: Vec<_> = members
        .iter()
        .zip(&member_loads)
        .map(|(m, loads)| Part {
            id: m.id,
            nodes: &m.nodes,
            dim: m.dim,
            params: &m.params,
            body: Body::Member(m.element.as_ref()),
            loads,
            ageing: material(m.id),
        })
        .collect();
    parts.extend(shells.iter().zip(&shell_loads).map(|(s, loads)| Part {
        id: s.id(),
        nodes: s.nodes(),
        dim: Dim::D3,
        params: &bare,
        body: Body::Surface(s.element()),
        loads,
        ageing: material(s.id()),
    }));
    let tendons = o
        .tendons
        .iter()
        .map(|t| t.0.build(execution))
        .collect::<Result<Vec<_>, _>>()?;
    let steel: Vec<_> = tendons.iter().map(|t| t.tendon.clone()).collect();
    let (list, combinations) = (o.stages(execution)?, o.combinations(execution)?);
    if !execution.edge_moments.is_empty() {
        return Err(EngineError::new(
            "ENG-E-0013",
            "stagedConstruction does not take `edge_moments`: use a finer mesh next to the supports.",
        )
        .into());
    }
    if !execution.rigid_links.is_empty() {
        return Err(EngineError::new(
            "ENG-E-0013",
            "stagedConstruction does not take `rigid_links`: join those nodes with short stiff members, or give the members `offset_i` and `offset_j`.",
        )
        .into());
    }
    let job = Job {
        model: &model,
        diaphragms: &execution.diaphragms,
        parts: &parts,
        ageing: &ageing,
        tendons: &steel,
        stages: &list,
        steps: o.steps(),
        second_order: o.second_order,
    };
    let outcome = stages::run(|| Backend, job, &combinations, &mut || check_cancel(cancel));
    cancel.check()?;
    let outcome = outcome?;
    step(cancel, progress, "stages", 4, total)?;
    let joints: BTreeSet<_> = members
        .iter()
        .flat_map(|m| m.joints.iter().map(|n| n.id))
        .collect();
    let write = |mut case: CaseResults| {
        case.nodes.retain(|n| !joints.contains(&n.id));
        case_json(&case)
    };
    let (mut accumulated, mut records) = (vec![], vec![]);
    for (index, stage) in list.iter().enumerate() {
        cancel.check()?;
        let state = &outcome.stages[index];
        let results = outcome.stage(index, cuts)?;
        accumulated.extend(results.map(write));
        let balance = state.equilibrium();
        let mut record = json!({"id": stage.id, "time": stage.time,
            "load": [balance.applied_force_sum[0], balance.applied_force_sum[1],
                balance.applied_force_sum[2]]});
        let forces: Vec<_> = steel
            .iter()
            .enumerate()
            .filter_map(|(i, t)| Some(json!({"id": t.id, "forces": state.tendon(i)?})))
            .collect();
        if !forces.is_empty() {
            record["tendons"] = json!(forces);
        }
        if o.changes {
            if let Some(change) = outcome.change(index, cuts)? {
                record["change"] = write(change);
            }
        }
        records.push(record);
        step(cancel, progress, "stage", index + 5, total)?;
    }
    document["cases"] = Value::Array(accumulated);
    let combined = outcome.combinations(&combinations, cuts)?;
    let combined = combined.into_iter().zip(&combinations);
    document["combinations"] = combined
        .map(|(case, c)| json!({"id": c.id, "results": write(case)}))
        .collect();
    let mut staged = json!({ "stages": records });
    if !tendons.is_empty() {
        let written = tendons.iter().map(|t| {
            let initial: Vec<_> = t.tendon.segments.iter().map(|s| s.force).collect();
            let parts: Vec<_> = t.tendon.segments.iter().map(|s| s.part.0).collect();
            json!({"id": t.tendon.id, "places": t.places, "parts": parts,
                "stressed": initial, "elongation": t.elongation})
        });
        staged["tendons"] = written.collect();
    }
    if let Some(columns) = shortening(o, &outcome)? {
        staged["columns"] = columns;
    }
    document["staged"] = staged;
    if let Some(warning) = scale::rotations(execution, document) {
        push_diagnostic(document, warning);
    }
    if let Some(text) = coarse(execution, o) {
        push_warning(document, "API-W-LATERAL-PARTS", text);
    }
    let stages = list.iter().zip(&outcome.stages);
    let mut lasting: Vec<_> = stages
        .map(|(stage, state)| (format!("Stage {}", stage.id), state.long_term()))
        .collect();
    lasting.extend(combinations.iter().enumerate().map(|(i, c)| {
        let share = outcome.combination_long_term(i);
        (format!("Combination {}", c.id), share)
    }));
    let found: Vec<_> = lasting
        .into_iter()
        .filter_map(|(name, share)| Some((name, share?)))
        .collect();
    // One warning, for the state that holds the least.
    if let Some((name, share)) = found.iter().min_by(|a, b| a.1.total_cmp(&b.1)) {
        let others = match found.len() - 1 {
            0 => String::new(),
            n => format!(" It also happens in {n} more of the stages and combinations."),
        };
        push_warning(document, "API-W-LONG-TERM-BUCKLING", format!(
            "{name}: if its axial forces stay, creep will make the structure buckle. With the stiffness left when creep ends it holds {share:.3} times them.{others} The deflections are only those of the times asked for, and they go on growing: brace the structure, stiffen it, or load it less."
        ));
    }
    Ok(())
}

/// Asymmetry of a section over its radius of gyration that counts as one.
const ASYMMETRY: f64 = 1e-3;

/// Members divided in so few parts that they turn over later than they should, by more than 5 %
/// with two parts or 1 % with four: measured in provenance/ENG-ANL-019.md.
fn coarse(e: &input::Execution, o: &Options) -> Option<String> {
    let parts = e.member_parts();
    let error = match parts {
        2 => "13 %",
        4 => "2 %",
        8 => return None,
        _ => "any amount, because one part does not turn over between its nodes",
    };
    let one_sided = |section: &str| {
        let section = e.model.sections.iter().find(|s| s.id == section)?;
        let value = |name| {
            let found = section.properties.iter().find(|p| p.name == name);
            found.map(|p| p.value)
        };
        let given = engine_elements_frame3d::THIN_WALLS.map(value);
        given.iter().flatten().next()?;
        let radius = engine_core::math::sqrt((value("Iy")? + value("Iz")?) / value("A")?);
        let [.., y, z] = given.map(|v| v.unwrap_or(0.0).abs());
        Some(y.max(z) > ASYMMETRY * radius)
    };
    let members = e
        .model
        .members
        .iter()
        .filter(|m| match one_sided(&m.section) {
            Some(asymmetric) => asymmetric || parts == 1,
            None => false,
        });
    let found: Vec<_> = members.map(|m| m.id.0).collect();
    let first = found.first().filter(|_| o.second_order)?;
    let others = match found.len() - 1 {
        0 => String::new(),
        n => format!(" and {n} more"),
    };
    Some(format!(
        "Member {first}{others}: with member_parts = {parts}, the load that turns over a member of this section between its nodes can come out too high, on the unsafe side, by {error}. Use {} or more.",
        (2 * parts).max(4)
    ))
}

fn with_temperature(member: &Member) -> Vec<Vec<MemberLoad>> {
    let each = member.loads.iter().zip(&member.temperature);
    each.map(|(loads, change)| {
        let strain = change.map(|c| MemberLoad::InitialStrain {
            axial: c.alpha_per_kelvin * c.delta_t_kelvin,
            curvature: [0.0; 2],
        });
        loads.iter().cloned().chain(strain).collect()
    })
    .collect()
}

fn shortening(o: &Options, outcome: &stages::Outcome<'_>) -> Result<Option<Value>, Failure> {
    let Some(input::Object(asked)) = &o.shortening else {
        return Ok(None);
    };
    let nodes = |c: &input::Object<crate::staged::Column>| {
        let nodes = c.0.nodes.iter();
        nodes.map(|n| engine_core::NodeId(*n)).collect()
    };
    let columns: Vec<Vec<_>> = asked.columns.iter().map(nodes).collect();
    let reference = asked.columns.iter().position(|c| c.0.id == asked.reference);
    let found = stages::shortening(
        outcome,
        &columns,
        reference.unwrap_or(0),
        o.stage(&asked.stage)?,
    )?;
    let written = asked.columns.iter().zip(found).map(|(column, levels)| {
        let levels: Vec<_> = levels
            .iter()
            .map(|l| {
                json!({"node": l.node.0, "stage": o.stages[l.built].0.id, "before": l.before,
                    "after": l.after, "differential": l.differential, "raised": l.raised,
                    "longer": l.longer})
            })
            .collect();
        json!({"id": column.0.id, "levels": levels})
    });
    Ok(Some(written.collect()))
}
