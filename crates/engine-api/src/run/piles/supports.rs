//! Groups of piles of `foundations`: the reactions of the structure as loads of a group.
use super::groups;
use crate::concrete_sections::within;
use crate::foundations;
use crate::input::Object;
use crate::piles::{turned, GroupLoad, GroupSupport, Options};
use crate::run::concrete_members::forces::{number, results};
use crate::run::concrete_members::warn;
use crate::run::Failure;
use crate::CancelToken;
use engine_core::EngineError;
use serde_json::{json, Value};

/// Forces that a column gives.
const FORCES: usize = 6;

/// Adds `piles` and `pile_groups` to a document with the results.
pub(in crate::run) fn execute(
    all: &foundations::Options,
    options: &Options,
    cancel: &CancelToken,
    document: &mut Value,
) -> Result<(), Failure> {
    let mut found = Vec::with_capacity(options.groups.len());
    let mut unchecked = Vec::new();
    for Object(group) in &options.groups {
        cancel.check()?;
        let support = options.support(&group.id)?;
        let mut cases = Vec::with_capacity(support.loads.len());
        for from in &support.loads {
            let weight = all.weight_factor(from);
            cases.push(loads(document, support, from, weight)?);
        }
        let cases: Vec<_> = cases.iter().map(Vec::as_slice).collect();
        found.push(groups::execute(
            options,
            group,
            &cases,
            cancel,
            &mut unchecked,
        )?);
    }
    super::singles(options, cancel, document)?;
    document["pile_groups"] = json!(found);
    warn(document, &unchecked);
    Ok(())
}

/// The load of a case, or every combination of the extremes of a spectrum.
pub(in crate::run) fn loads(
    document: &Value,
    support: &GroupSupport,
    from: &str,
    weight: f64,
) -> Result<Vec<Object<GroupLoad>>, Failure> {
    let place = within(format!("In group {}", support.group));
    let axes = support.axes().map_err(&place)?;
    let mut ends = Vec::with_capacity(2);
    for (case, _) in results(document, from)? {
        ends.push(read(case, support, from).map_err(&place)?);
    }
    let load = |forces: &[f64]| {
        let columns = support.columns.iter().zip(forces.chunks_exact(FORCES));
        let columns = columns.map(|(c, f)| (c.0.column.clone(), turned(&axes, f)));
        Object(GroupLoad::new(from, weight, columns.collect()))
    };
    let [one, other] = ends.as_slice() else {
        return Ok(ends.iter().map(|forces| load(forces)).collect());
    };
    if support.columns.len() > 1 {
        let text = format!(
            "the extremes of {from} do not act together, and a group takes those of a spectrum only under one column."
        );
        return Err(place(EngineError::new("ENG-E-0010", text)).into());
    }
    let free: Vec<usize> = (0..FORCES).filter(|&k| one[k] != other[k]).collect();
    let end = |v: usize| {
        let mut forces = one.clone();
        for (bit, &k) in free.iter().enumerate() {
            if v >> bit & 1 == 1 {
                forces[k] = other[k];
            }
        }
        load(&forces)
    };
    Ok((0..1usize << free.len()).map(end).collect())
}

/// The opposite of the reactions of its nodes, in the axes of the model.
fn read(case: &Value, support: &GroupSupport, from: &str) -> Result<Vec<f64>, EngineError> {
    let mut forces = Vec::with_capacity(FORCES * support.columns.len());
    for Object(under) in &support.columns {
        let mut nodes = case["nodes"].as_array().into_iter().flatten();
        let node = nodes.find(|n| n["id"] == under.node).ok_or_else(|| {
            let text = format!("{from} has no reaction of node {}.", under.node);
            EngineError::new("ENG-E-0012", text)
        })?;
        forces.extend((0..FORCES).map(|i| 0.0 - number(&node["reactions"][i])));
    }
    Ok(forces)
}
