//! What the analyses of vibration share: damping, what excites the structure, and the nodes
//! and members whose response is asked for.
use crate::{
    analysis_input::Analysis,
    extensions::optional,
    input::{Execution, Object},
};
use engine_analysis::dynamics::damping::{ModalDamping, Rayleigh};
use engine_core::{EResult, EngineError, EntityRef, MemberId, NodeId};
use serde::Deserialize;

pub(crate) mod footfall;
pub(crate) mod harmonic;
pub(crate) mod instants;
pub(crate) mod moving_loads;
pub(crate) mod random_vibration;
pub(crate) mod time_history;

pub(crate) fn invalid(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0010", message)
}

pub(crate) fn missing(message: impl Into<String>) -> EngineError {
    EngineError::new("ENG-E-0003", message)
}

/// Damping proportional to mass and stiffness: by its two factors, or by the ratios of two
/// frequencies.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RayleighInput {
    #[serde(default, deserialize_with = "optional")]
    mass: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    stiffness: Option<f64>,
    #[serde(default, deserialize_with = "optional")]
    frequencies: Option<[f64; 2]>,
    #[serde(default, deserialize_with = "optional")]
    ratios: Option<[f64; 2]>,
}

impl RayleighInput {
    pub fn build(&self) -> EResult<Rayleigh> {
        match (self.frequencies, self.ratios, self.mass, self.stiffness) {
            (Some(frequencies), Some(ratios), None, None) => Rayleigh::through(frequencies, ratios),
            (None, None, mass, stiffness) if mass.is_some() || stiffness.is_some() => {
                Ok(Rayleigh {
                    mass: mass.unwrap_or(0.0),
                    stiffness: stiffness.unwrap_or(0.0),
                })
            }
            _ => Err(invalid(
                "`rayleigh` needs either `frequencies` and `ratios`, or `mass` and `stiffness`.",
            )),
        }
    }
}

/// Damping of the modes, from the three fields that every analysis by modes has.
pub(crate) fn modal_damping(
    ratio: Option<f64>,
    each: Option<&Vec<f64>>,
    rayleigh: Option<&Object<RayleighInput>>,
) -> EResult<ModalDamping> {
    match (ratio, each, rayleigh) {
        (Some(ratio), None, None) => Ok(ModalDamping::Uniform(ratio)),
        (None, Some(ratios), None) => Ok(ModalDamping::PerMode(ratios.clone())),
        (None, None, Some(Object(r))) => Ok(ModalDamping::Rayleigh(r.build()?)),
        _ => Err(invalid(
            "a solution by modes needs exactly one of `damping`, `mode_damping`, and `rayleigh`.",
        )),
    }
}

/// Number of modes of a solution by modes.
pub(crate) fn mode_count(count: Option<usize>) -> EResult<usize> {
    let count = count.unwrap_or(0);
    if count == 0 || count > crate::MAX_JSON_ARRAY_ITEMS {
        return Err(invalid(format!(
            "a solution by modes needs `mode_count` from 1 to {}.",
            crate::MAX_JSON_ARRAY_ITEMS
        )));
    }
    Ok(count)
}

/// Viscous damper between two nodes, or between a node and the ground.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Damper {
    pub id: String,
    pub node: u32,
    #[serde(default, deserialize_with = "optional")]
    pub other_node: Option<u32>,
    pub direction: [f64; 3],
    pub coefficient: f64,
    /// Of the velocity, only in a nonlinear history; one unless given.
    #[serde(default, deserialize_with = "optional")]
    pub exponent: Option<f64>,
}

/// Damping of the material of some members and shells.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PartDamping {
    #[serde(default)]
    pub members: Vec<u32>,
    #[serde(default)]
    pub shells: Vec<u32>,
    /// Viscous matrix over their stiffness, s.
    #[serde(default, deserialize_with = "optional")]
    pub stiffness: Option<f64>,
    /// Imaginary stiffness over the real one.
    #[serde(default, deserialize_with = "optional")]
    pub loss_factor: Option<f64>,
}

/// What acts: a load case or the ground along a direction.
pub(crate) fn source(
    e: &Execution,
    place: &str,
    case: Option<&String>,
    direction: Option<[f64; 3]>,
) -> EResult<engine_analysis::dynamics::excitation::Excitation> {
    use engine_analysis::dynamics::excitation::Excitation;
    match (case, direction) {
        (Some(case), None) => {
            check_case(e, place, case)?;
            Ok(Excitation::Case(engine_contracts::CaseRef(case.clone())))
        }
        (None, Some(direction)) => {
            if direction == [0.0; 3] {
                return Err(invalid(format!("{place}: `direction` must not be zero.")));
            }
            Ok(Excitation::Ground(direction))
        }
        _ => Err(invalid(format!(
            "{place}: give either `case`, for its loads, or `direction`, for the ground."
        ))),
    }
}

pub(crate) fn check_case(e: &Execution, place: &str, case: &str) -> EResult<()> {
    if e.model.cases.iter().any(|c| c.name == case) {
        return Ok(());
    }
    Err(missing(format!("{place}: case {case} does not exist.")))
}

pub(crate) fn check_nodes<'a>(
    e: &Execution,
    place: &str,
    nodes: impl IntoIterator<Item = &'a u32>,
) -> EResult<()> {
    for &id in nodes {
        if !e.model.nodes.iter().any(|n| n.id == NodeId(id)) {
            let mut error = missing(format!("{place}: node {id} does not exist."));
            error.entities.push(EntityRef::Node(NodeId(id)));
            return Err(error);
        }
    }
    Ok(())
}

pub(crate) fn check_members<'a>(
    e: &Execution,
    place: &str,
    members: impl IntoIterator<Item = &'a u32>,
) -> EResult<()> {
    for &id in members {
        let spring = e.springs.iter().any(|s| s.id == id);
        let isolator = e.isolators.iter().any(|i| i.id == id);
        if !spring && !isolator && !e.model.members.iter().any(|m| m.id == MemberId(id)) {
            let mut error = missing(format!("{place}: member {id} does not exist."));
            error.entities.push(EntityRef::Member(MemberId(id)));
            return Err(error);
        }
    }
    Ok(())
}

pub(crate) fn check_ids<'a>(place: &str, ids: impl IntoIterator<Item = &'a String>) -> EResult<()> {
    let mut seen = std::collections::BTreeSet::new();
    match ids.into_iter().find(|id| !seen.insert(*id)) {
        Some(id) => Err(EngineError::new(
            "ENG-E-0002",
            format!("{place}: id {id} is repeated."),
        )),
        None => Ok(()),
    }
}

fn check_dampers(e: &Execution, dampers: &[Object<Damper>]) -> EResult<()> {
    check_ids("dampers", dampers.iter().map(|d| &d.0.id))?;
    if let Some(Object(d)) = dampers.iter().find(|d| d.0.exponent.is_some()) {
        return Err(invalid(format!(
            "damper {}: `exponent` is only for the dampers of `nonlinear` in timeHistory.",
            d.id
        )));
    }
    check_places(e, dampers.iter().map(|d| &d.0))
}

fn check_places<'a>(e: &Execution, dampers: impl IntoIterator<Item = &'a Damper>) -> EResult<()> {
    for d in dampers {
        let place = format!("damper {}", d.id);
        check_nodes(e, &place, [d.node].iter().chain(&d.other_node))?;
        let still = d.direction == [0.0; 3] || d.other_node == Some(d.node);
        if still || d.coefficient < 0.0 {
            return Err(invalid(format!(
                "{place}: it needs two different nodes, a direction, and a coefficient that is not negative."
            )));
        }
    }
    Ok(())
}

/// `harmonic` accepts a loss factor, which means nothing in time.
fn check_parts(e: &Execution, parts: &[Object<PartDamping>], harmonic: bool) -> EResult<()> {
    for (i, Object(part)) in parts.iter().enumerate() {
        let place = format!("part_damping[{i}]");
        check_members(e, &place, &part.members)?;
        if let Some(id) = part
            .shells
            .iter()
            .find(|id| !e.shells.iter().any(|s| s.id == **id))
        {
            return Err(missing(format!("{place}: shell {id} does not exist.")));
        }
        if part.loss_factor.is_some() && !harmonic {
            return Err(invalid(format!(
                "{place}: `loss_factor` exists only in steady vibration; use `stiffness`, or the method harmonic."
            )));
        }
        let factors = [part.stiffness, part.loss_factor];
        if factors.iter().all(Option::is_none) || factors.iter().flatten().any(|v| *v < 0.0) {
            return Err(invalid(format!(
                "{place}: it needs a factor that is not negative."
            )));
        }
    }
    Ok(())
}

pub(crate) fn validate(e: &Execution) -> EResult<()> {
    match e.analyses.first() {
        Some(Analysis::TimeHistory { options }) => time_history::validate(e, &options.0),
        Some(Analysis::Harmonic { options }) => harmonic::validate(e, &options.0),
        Some(Analysis::RandomVibration { options }) => random_vibration::validate(e, &options.0),
        Some(Analysis::MovingLoads { options }) => moving_loads::validate(e, &options.0),
        Some(Analysis::Footfall { options }) => footfall::validate(e, &options.0),
        _ => Ok(()),
    }
}
