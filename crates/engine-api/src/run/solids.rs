//! Runs `solids`: flows first, then heat, and the stages that take what they found.
mod fields;
mod stress;

use super::*;
use crate::analysis_input::Analysis;
use crate::concrete_sections::within;
use crate::input::Object;
use crate::solids::{Body, Options};
use engine_elements_solid::SolidProblem;

pub(crate) fn budget(_: &input::Execution) -> usize {
    4
}

pub(crate) fn execute(
    e: &input::Execution,
    cancel: &CancelToken,
    progress: &mut dyn FnMut(Progress),
    document: &mut Value,
    total: usize,
) -> Result<(), Failure> {
    let Some(Analysis::Solids {
        options: Object(options),
    }) = e.analyses.first()
    else {
        return Err(EngineError::new("ENG-E-0012", "Inconsistent solid dispatch.").into());
    };
    let body = options.body()?;
    let mut found = json!({});
    if body.generated {
        found["mesh"] = mesh(&body);
    }
    let solved = flows(options, &body, cancel, &mut found)?;
    if options.stress.is_some() {
        stress::run(options, &body, &solved, cancel, document, &mut found)?;
    }
    step(cancel, progress, "solids", total - 1, total)?;
    document["solids"] = found;
    Ok(())
}

/// Solves the water and the heat, which the stages take, and adds their results.
fn flows(
    options: &Options,
    body: &Body,
    cancel: &CancelToken,
    found: &mut Value,
) -> Result<fields::Solved, Failure> {
    let mut solved = fields::Solved::default();
    if let Some(Object(seepage)) = &options.seepage {
        found["seepage"] = fields::seepage(seepage, body, cancel, &mut solved)?;
    }
    if let Some(Object(heat)) = &options.heat {
        found["heat"] = fields::heat(heat, body, cancel, &mut solved)?;
    }
    Ok(solved)
}

/// Each stage with its nodal forces.
pub(super) type StageForces = Vec<(String, Vec<f64>)>;

/// The body of `stress`, and the forces of each stage if `loads`; None without `stress`.
pub(super) fn equations(
    options: &Options,
    loads: bool,
    cancel: &CancelToken,
) -> Result<Option<(SolidProblem, StageForces)>, Failure> {
    let body = options.body()?;
    let Some(Object(stress)) = &options.stress else {
        return Ok(None);
    };
    let problem = stress::problem(stress, &body)?;
    let mut forces = vec![];
    if loads {
        let solved = flows(options, &body, cancel, &mut json!({}))?;
        let plans = stress.plans(&body, options)?;
        for (plan, Object(stage)) in plans.iter().zip(&stress.stages) {
            let loads = stress::with_fields(plan, &solved);
            forces.push((stage.id.clone(), problem.equivalent_forces(&loads)?));
        }
    }
    Ok(Some((problem, forces)))
}

/// Only the coordinates that the domain has.
fn plane<const N: usize>(values: [f64; N], count: usize) -> Value {
    json!(values[..count])
}

/// Nodes and cells that the engine made from the blocks.
fn mesh(body: &Body) -> Value {
    let nodes = body.mesh.nodes().iter();
    let nodes: Vec<Value> = nodes.map(|x| plane(*x, body.dim())).collect();
    let cells: Vec<&Vec<usize>> = body.mesh.cells().iter().map(|c| &c.nodes).collect();
    json!({"nodes": nodes, "cells": cells})
}

/// A stop asked for in the middle of a solution is a cancellation, not a failure.
fn stopped<T>(result: Result<T, EngineError>, cancel: &CancelToken) -> Result<T, Failure> {
    cancel.check()?;
    result.map_err(Failure::from)
}
