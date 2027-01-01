//! Solves `model.struts`: in each case and combination, the strut of a bay is the diagonal that
//! the sway compresses, and the other one has no force.
//!
//! The halves of a pair have `N₁` and `N₂`. The strut has their difference, which is what the
//! sway of the bay gives them, and what both have in common goes back to the frame. The same
//! change of length, without stress, in both halves does it, whatever joins their nodes. Each
//! pair has a case of its own with a unit change, and the structure stays linear: a case takes
//! the change that it needs, and a combination, the one that its cases lack.
use super::advanced::check_cancel;
use super::*;
use crate::struts::place;
use engine_analysis::results::recover_at;
use engine_linalg::{DMat, LinAlgBackend};
use std::cmp::Ordering;

/// Change of length over length in the cases of the pairs.
const UNIT: f64 = 1e-4;
/// Most changes of side before saying that there is no solution.
const MOST_TURNS: usize = 50;
/// Axial force over the largest one of the pairs that is only rounding.
const ROUNDING: f64 = 1e-9;

/// Name of the case of a pair, which no input can have.
fn name(id: &str) -> String {
    format!("\u{0}{id}")
}

fn hidden(name: &Value) -> bool {
    name.as_str().is_some_and(|name| name.starts_with('\u{0}'))
}

/// Adds the cases of the pairs after those of the model.
pub(super) fn add_cases(e: &mut input::Execution) {
    for strut in &e.struts {
        e.model.cases.push(engine_model::LoadCase {
            name: name(&strut.id),
            loads: vec![],
        });
        let change = |member| input::TemperatureLoad {
            member: engine_core::MemberId(member),
            alpha_per_kelvin: 1.0,
            delta_t_kelvin: UNIT,
            gradient_kelvin_per_m: [0.0; 2],
        };
        e.temperature
            .push(strut.members.into_iter().map(change).collect());
        e.loads.push(vec![]);
        e.self_weight.push(None);
        e.seismic.push(None);
        e.settlements.push(vec![]);
        e.surface_loads.push(vec![]);
        e.pressure_loads.push(vec![]);
        e.shell_loads.push(Default::default());
        e.has_area_loads.push(false);
    }
}

/// Gives each case the change of length of its pairs, and each combination, the rest.
pub(super) fn settle(
    e: &mut input::Execution,
    members: &mut [Member],
    cancel: &CancelToken,
) -> Result<(), Failure> {
    let pairs = e.struts.len();
    let cases = e.model.cases.len() - pairs;
    let mut places = Vec::with_capacity(pairs);
    for strut in &e.struts {
        places.push([place(e, strut.members[0])?, place(e, strut.members[1])?]);
    }
    let all = axials(e, members, &places, cancel)?;
    let (own, units) = all.split_at(cases);
    let solve = |axials: &[[f64; 2]], what: &str| {
        lengths(axials, units).map_err(|error| {
            crate::concrete_sections::within(format!("model.struts, {what}"))(error)
        })
    };
    let mut changes = Vec::with_capacity(cases);
    for (case, axials) in e.model.cases.iter().zip(own) {
        cancel.check()?;
        changes.push(solve(axials, &case.name)?);
    }
    for combination in &mut e.model.combinations {
        cancel.check()?;
        let mut sum = vec![[0.0; 2]; pairs];
        let mut given = vec![0.0; pairs];
        for term in &combination.terms {
            // Validation tells when one is missing.
            let case = e.model.cases[..cases]
                .iter()
                .position(|c| c.name == term.case);
            let Some(case) = case else { continue };
            for pair in 0..pairs {
                given[pair] += term.factor * changes[case][pair];
                for half in 0..2 {
                    sum[pair][half] += term.factor * own[case][pair][half];
                }
            }
        }
        let needed = solve(&sum, &combination.id)?;
        for ((strut, needed), given) in e.struts.iter().zip(needed).zip(given) {
            combination.terms.push(engine_model::CaseFactor {
                case: name(&strut.id),
                factor: needed - given,
            });
        }
    }
    for (case, changes) in changes.iter().enumerate() {
        for (place, change) in places.iter().zip(changes) {
            for &index in place {
                let heat = &mut members[index].temperature[case];
                let before = heat.map_or(0.0, |c| c.alpha_per_kelvin * c.delta_t_kelvin);
                *heat = Some(temperature::Change {
                    alpha_per_kelvin: 1.0,
                    delta_t_kelvin: before + change * UNIT,
                });
            }
        }
    }
    Ok(())
}

/// Axial force of both halves of every pair, in every case.
fn axials(
    e: &input::Execution,
    members: &[Member],
    places: &[[usize; 2]],
    cancel: &CancelToken,
) -> Result<Vec<Vec<[f64; 2]>>, Failure> {
    let divided = divide::with_joints(&e.model, members);
    let model = temperature::model_for_system(&divided, members, &e.temperature)?;
    let shells = crate::shells::build(e)?;
    let contributions = assemble_elements(&divided, members, &shells)?;
    let mut system = linear_system(e, model.as_ref(), &contributions)?;
    let cases = e.model.cases.iter();
    let cases: Vec<_> = cases.map(|c| (CaseRef(c.name.clone()), 1.0)).collect();
    let solved = StaticLinear::run_about_with_check(&mut system, &cases, [0.0; 3], &mut || {
        check_cancel(cancel)
    });
    cancel.check()?;
    let mut all = Vec::with_capacity(cases.len());
    for (case, solution) in solved?.cases.iter().enumerate() {
        let axial = |index: usize| -> Result<f64, EngineError> {
            let member = &members[index];
            let heated = temperature::recovery_bar(member, &[(case, 1.0)])?;
            let element: &dyn Element = match &heated {
                Some(bar) => bar,
                None => member.element.as_ref(),
            };
            let view = MemberRecovery {
                id: member.id,
                nodes: &member.nodes,
                element,
                dim: member.dim,
                params: &member.params,
                committed: &[],
                loads: &member.loads[case],
                stations: None,
            };
            let global = &solution.global_displacements;
            let found = recover_at(&view, system.dof_map(), global, &[0.5])?;
            Ok(found[0][0])
        };
        let mut found = Vec::with_capacity(places.len());
        for &[first, second] in places {
            found.push([axial(first)?, axial(second)?]);
        }
        all.push(found);
    }
    Ok(all)
}

/// Unit changes that leave one half of each pair without force and the other one compressed.
fn lengths(axials: &[[f64; 2]], units: &[Vec<[f64; 2]>]) -> Result<Vec<f64>, EngineError> {
    let pairs = axials.len();
    let sizes = axials.iter().flatten().map(|n| n.abs());
    let slack = ROUNDING * sizes.fold(0.0, f64::max);
    let mut idle: Vec<usize> = axials.iter().map(|[a, b]| usize::from(a < b)).collect();
    for _ in 0..MOST_TURNS {
        let (mut matrix, mut right) = (Vec::with_capacity(pairs * pairs), vec![]);
        for (pair, &half) in idle.iter().enumerate() {
            matrix.extend(units.iter().map(|unit| unit[pair][half]));
            right.push(-axials[pair][half]);
        }
        let matrix = DMat::new(pairs, pairs, matrix)?;
        let found = Backend.solve_dense(&matrix, &DMat::new(pairs, 1, right)?)?;
        let changes = found.values();
        let mut turned = false;
        for (pair, half) in idle.iter_mut().enumerate() {
            let added = units
                .iter()
                .zip(changes)
                .map(|(u, c)| c * u[pair][1 - *half]);
            let working = axials[pair][1 - *half] + added.sum::<f64>();
            if working > slack {
                *half = 1 - *half;
                turned = true;
            }
        }
        if !turned {
            return Ok(changes.to_vec());
        }
    }
    Err(EngineError::new(
        "ENG-E-0007",
        "the struts change sides without end.",
    ))
}

/// Takes the cases of the pairs out, and writes the strut of each bay in the others.
pub(super) fn write(e: &mut input::Execution, document: &mut Value) {
    let cases = e.model.cases.len() - e.struts.len();
    e.model.cases.truncate(cases);
    e.temperature.truncate(cases);
    e.loads.truncate(cases);
    e.self_weight.truncate(cases);
    e.seismic.truncate(cases);
    e.settlements.truncate(cases);
    e.surface_loads.truncate(cases);
    e.pressure_loads.truncate(cases);
    e.shell_loads.truncate(cases);
    e.has_area_loads.truncate(cases);
    for combination in &mut e.model.combinations {
        let terms = combination.terms.len() - e.struts.len();
        combination.terms.truncate(terms);
    }
    let found = |case: &Value| -> Value {
        let rows = e.struts.iter().map(|strut| {
            let axial = |id: u32| {
                let all = case["members"].as_array().into_iter().flatten();
                let own = all.into_iter().find(|m| m["id"] == id);
                own.and_then(|m| m["stations"][0]["forces_local"][0].as_f64())
                    .unwrap_or(0.0)
            };
            let [a, b] = strut.members.map(|id| (id, -axial(id)));
            let (member, force) = match a.1.total_cmp(&b.1) {
                Ordering::Less => b,
                _ => a,
            };
            json!({"id": strut.id, "member": member, "force": force.max(0.0)})
        });
        rows.collect()
    };
    if let Some(all) = document["cases"].as_array_mut() {
        all.retain(|case| !hidden(&case["case"]));
        for case in all {
            case["struts"] = found(case);
        }
    }
    for combination in document["combinations"]
        .as_array_mut()
        .into_iter()
        .flatten()
    {
        let results = &mut combination["results"];
        results["struts"] = found(results);
    }
}
