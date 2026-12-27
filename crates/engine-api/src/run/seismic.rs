//! Equivalent lateral force of a case (`cases[].seismic_load`).
//!
//! [`engine_loads::seismic`] shares the force. Here the weight comes from the cases of the
//! model, with the loads and the own weight of their elements, and the result becomes
//! ordinary nodal loads before any method starts. The rest of the engine does not know that
//! the load exists, so it works in every analysis and combination.

use super::*;
use crate::analysis_input::CaseFactor;
use crate::input::{Execution, Object};
use engine_core::{EResult, NodeId};
use engine_loads::seismic::{
    lateral_forces, BaseShear, LateralForce, LateralForces, TorsionAmplification,
};
use engine_model::{DofValue, NodalLoad};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Input {
    pub direction: [f64; 3],
    /// Cases whose downward loads are the seismic weight, with their factors.
    pub weight: Vec<Object<CaseFactor>>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    pub coefficient: Option<f64>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    pub base_shear: Option<f64>,
    pub exponent: f64,
    #[serde(default)]
    pub eccentricity: f64,
    #[serde(default, deserialize_with = "amplification")]
    pub torsion_amplification: Option<Object<Amplification>>,
    #[serde(default, deserialize_with = "crate::extensions::optional")]
    pub base: Option<f64>,
}

/// `torsion_amplification`, here and in the directions of a spectrum.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Amplification {
    pub limit: f64,
    pub maximum: f64,
}

impl Amplification {
    pub fn rule(&self) -> TorsionAmplification {
        TorsionAmplification {
            limit: self.limit,
            maximum: self.maximum,
        }
    }
}

/// Null is an error, not an absent field.
pub(crate) fn amplification<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<Object<Amplification>>, D::Error> {
    Object::<Amplification>::deserialize(d).map(Some)
}

fn invalid(case: &str, message: &str) -> EngineError {
    EngineError::new(
        "ENG-E-0010",
        format!("Case {case}, seismic_load: {message}"),
    )
}

/// References and options that need no geometry.
pub(crate) fn validate(e: &Execution) -> EResult<()> {
    for (index, load) in e.seismic.iter().enumerate() {
        let Some(load) = load else { continue };
        let name = &e.model.cases[index].name;
        if e.stories.stories.is_empty() {
            return Err(invalid(name, "model.stories is required."));
        }
        if load.coefficient.is_some() == load.base_shear.is_some() {
            return Err(invalid(name, "declare either coefficient or base_shear."));
        }
        // The forces and the stiffness of the stories are those of the earthquake alone.
        if !e.model.cases[index].loads.is_empty()
            || !e.loads[index].is_empty()
            || !e.temperature[index].is_empty()
            || !e.surface_loads[index].is_empty()
            || !e.pressure_loads[index].is_empty()
            || !e.shell_loads[index].is_empty()
            || e.has_area_loads[index]
            || e.self_weight[index].is_some()
        {
            return Err(invalid(
                name,
                "the case has other loads; put them in another case and combine them.",
            ));
        }
        if let Some(Object(rule)) = &load.torsion_amplification {
            rule.rule()
                .validate()
                .map_err(|error| invalid(name, &error.message))?;
            if load.eccentricity == 0.0 {
                return Err(invalid(
                    name,
                    "torsion_amplification needs an eccentricity.",
                ));
            }
            if !e.isolators.is_empty() || e.springs.iter().any(|s| s.kind == "spring.nonlinear") {
                return Err(EngineError::new(
                    "ENG-E-0013",
                    format!("Case {name}, seismic_load: torsion_amplification needs a linear structure."),
                ));
            }
        }
        if load.weight.is_empty() {
            return Err(invalid(name, "weight needs at least one case."));
        }
        let mut weighed = None;
        for (i, Object(term)) in load.weight.iter().enumerate() {
            let Some(case) = e.model.cases.iter().position(|c| c.name == term.case) else {
                return Err(EngineError::new(
                    "ENG-E-0003",
                    format!(
                        "Case {name}, seismic_load: missing weight case {}.",
                        term.case
                    ),
                ));
            };
            if load.weight[..i].iter().any(|t| t.0.case == term.case) {
                return Err(EngineError::new(
                    "ENG-E-0002",
                    format!(
                        "Case {name}, seismic_load: weight case {} is repeated.",
                        term.case
                    ),
                ));
            }
            if !term.factor.is_finite() || term.factor < 0.0 {
                return Err(invalid(name, "the factors of weight must be nonnegative."));
            }
            let heated =
                !e.temperature[case].is_empty() || !e.shell_loads[case].temperatures.is_empty();
            if e.seismic[case].is_some() || heated {
                return Err(invalid(
                    name,
                    "a case of weight has a seismic load or temperature, which are not weight.",
                ));
            }
            if e.self_weight[case].is_some() && weighed.replace(case).is_some() {
                return Err(invalid(
                    name,
                    "two cases of weight have self_weight, so the structure would count twice.",
                ));
            }
        }
    }
    Ok(())
}

/// Forces of every case with a seismic load, by the index of the case.
pub(crate) type Resolved = Vec<(usize, LateralForces)>;

/// Finds the forces, without changing the model. `amplify` also solves the cases that amplify
/// their torsion; otherwise they keep the original one.
pub(crate) fn resolve(e: &Execution, amplify: Option<&CancelToken>) -> Result<Resolved, Failure> {
    if e.seismic.iter().all(Option::is_none) {
        return Ok(vec![]);
    }
    let model = &e.model;
    let members = build_members(e, 1)?;
    let shells = crate::shells::build(e)?;
    let contributions = assemble_elements(model, &members, &shells)?;
    let map = DofMap::new(&model.nodes)?;
    let points: BTreeMap<_, _> = model.nodes.iter().map(|n| (n.id, n.coordinates)).collect();
    let plane = model.nodes.iter().all(|n| n.dim == Dim::D2);
    let (dim, vertical) = if plane {
        (Dim::D2, engine_core::Dof::Uy)
    } else {
        (Dim::D3, engine_core::Dof::Uz)
    };
    let levels: Vec<_> = e
        .stories
        .stories
        .iter()
        .map(|s| [s.bottom, s.top])
        .collect();
    // Several cases, such as both directions and signs, share the weight of the same loads.
    let mut downward: Vec<BTreeMap<NodeId, f64>> = vec![BTreeMap::new(); model.cases.len()];
    for (case, weights) in model.cases.iter().zip(&mut downward) {
        for load in &case.loads {
            for value in load.values.iter().filter(|v| v.dof == vertical) {
                *weights.entry(load.node).or_default() -= value.value;
            }
        }
    }
    let positions: BTreeMap<_, _> = model
        .cases
        .iter()
        .enumerate()
        .map(|(i, c)| (c.name.as_str(), i))
        .collect();
    for contribution in &contributions {
        for load in &contribution.loads {
            let Some(&case) = positions.get(load.case.0.as_str()) else {
                continue;
            };
            for (&index, value) in contribution.location.iter().zip(&load.values) {
                let (node, dof) = map.label(index)?;
                if dof == vertical {
                    *downward[case].entry(node).or_default() -= value;
                }
            }
        }
    }
    let forces = |index: usize, load: &Input, factors: &[f64]| {
        let mut weights = BTreeMap::new();
        for Object(term) in &load.weight {
            let case = positions[term.case.as_str()];
            for (&node, weight) in &downward[case] {
                *weights.entry(node).or_default() += term.factor * weight;
            }
        }
        let shear = match (load.coefficient, load.base_shear) {
            (Some(value), _) => BaseShear::Coefficient(value),
            (None, value) => BaseShear::Total(value.unwrap_or(0.0)),
        };
        let pattern = LateralForce {
            direction: load.direction,
            shear,
            exponent: load.exponent,
            eccentricity: load.eccentricity,
            base: load.base,
        };
        lateral_forces(&points, &weights, dim, &levels, &pattern, factors).map_err(|mut error| {
            let case = &model.cases[index].name;
            error.message = format!("Case {case}, seismic_load: {}", error.message);
            error
        })
    };
    let mut resolved = Vec::new();
    for (index, load) in e.seismic.iter().enumerate() {
        if let Some(load) = load {
            resolved.push((index, forces(index, load, &[])?));
        }
    }
    let Some(cancel) = amplify else {
        return Ok(resolved);
    };
    let rules: Vec<_> = e
        .seismic
        .iter()
        .enumerate()
        .filter_map(|(index, load)| {
            let load = load.as_ref()?;
            Some((index, load, load.torsion_amplification.as_ref()?.0.rule()))
        })
        .collect();
    if rules.is_empty() {
        return Ok(resolved);
    }
    // The displacements that the original torsion gives, without settlements.
    let mut loaded = model.clone();
    apply(&mut loaded, &resolved);
    let held: Vec<_> = e
        .prescribed
        .iter()
        .map(|p| engine_assembly::PrescribedDof { value: 0.0, ..*p })
        .collect();
    let mut system = LinearSystem::from_model_with_links(
        Backend,
        &loaded,
        &contributions,
        &held,
        &e.diaphragms,
        &e.rigid_links,
    )?;
    let cases: Vec<_> = rules
        .iter()
        .map(|(index, ..)| (CaseRef(model.cases[*index].name.clone()), 1.0))
        .collect();
    let solved = StaticLinear::run_about_with_check(&mut system, &cases, [0.0; 3], &mut || {
        advanced::check_cancel(cancel)
    });
    cancel.check()?;
    let stories = crate::stories::build(e)?;
    for ((index, load, rule), solution) in rules.into_iter().zip(solved?.cases) {
        let Some((_, found)) = resolved.iter_mut().find(|(case, _)| *case == index) else {
            continue;
        };
        let ratios = stories.twist_ratios(&map, &solution.global_displacements, found.direction)?;
        let factors: Vec<_> = ratios.into_iter().map(|r| rule.factor(r)).collect();
        *found = forces(index, load, &factors)?;
    }
    Ok(resolved)
}

/// Turns the forces into nodal loads of their cases.
pub(crate) fn apply(model: &mut engine_model::Model, resolved: &Resolved) {
    for (case, forces) in resolved {
        for (&node, force) in &forces.nodes {
            let values = crate::areas::FORCES.into_iter().zip(*force);
            let values = values
                .filter(|(_, value)| *value != 0.0)
                .map(|(dof, value)| DofValue { dof, value })
                .collect();
            model.cases[*case].loads.push(NodalLoad { node, values });
        }
    }
}

/// `seismic_loads` of the results: what each story receives.
pub(crate) fn results(e: &Execution, resolved: &Resolved) -> Value {
    let rows = resolved.iter().map(|(case, forces)| {
        let load = e.seismic[*case].as_ref();
        let amplified = load.is_some_and(|l| l.torsion_amplification.is_some());
        let stories = e.stories.stories.iter().zip(&forces.stories).map(|(s, f)| {
            let mut row = json!({"id": s.id, "weight": f.weight, "force": f.force,
                "torsion": f.torsion, "center": f.center});
            if amplified {
                row["amplification"] = json!(f.amplification);
            }
            row
        });
        with_arrays(
            json!({"case": e.model.cases[*case].name, "direction": forces.direction,
                "weight": forces.weight, "base_shear": forces.base_shear}),
            [("stories", stories.collect())],
        )
    });
    Value::Array(rows.collect())
}

/// Adds to the stories of the cases with a seismic load how stiff they are along it.
pub(crate) fn add_stiffness(
    cases: &mut Value,
    stories: &engine_analysis::stories::Stories,
    solved: &[CaseResults],
    resolved: &Resolved,
) {
    for (case, forces) in resolved {
        let found = stories.stiffness(&solved[*case].stories, forces.direction);
        for (story, s) in found.into_iter().enumerate() {
            cases[*case]["stories"][story]["lateral"] = json!({"stiffness": s.stiffness,
                "ratio_above": s.ratio_above, "ratio_three_above": s.ratio_three_above,
                "torsion_ratio": s.torsion_ratio});
        }
    }
}
