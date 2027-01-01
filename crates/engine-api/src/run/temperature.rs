//! Public temperature change of a member.
//!
//! On a frame it becomes a `MemberLoad::InitialStrain`, with an optional linear
//! gradient over the section. On a linear truss the closed form stays in
//! `engine-elements-truss`: this module turns the equivalent joint forces into
//! nodal loads on a cloned model, and builds a per-case bar so recovery can
//! report the thermal axial.
//! `run` and `PreparedLinear::prepare` both assemble from [`model_for_system`].
//!
//! `respond` stays mechanical. P-Delta and buckling pass the change of a truss to its
//! geometric stiffness as an initial strain. The truss joint forces are
//! nodal loads of the assembled model, not a `MemberLoad`, so nodal
//! equilibrium still closes. A later modal rebuild from the original model
//! drops those injected loads; this module does not invent a thermal mass.

use super::*;
use engine_contracts::MemberLoad;
use engine_elements_truss::LinearTruss;
use std::borrow::Cow;

/// One finite uniform change stored on a member for a single case.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Change {
    /// Linear expansion coefficient, 1/K.
    pub alpha_per_kelvin: f64,
    /// Uniform temperature change, K.
    pub delta_t_kelvin: f64,
}

/// Per-case change for `id`. A repeated member in one case is ENG-E-0002.
///
/// A bar keeps the change and [`with_joint_forces`] applies it. A frame receives
/// it as an initial strain in `loads`, so its vector and its diagrams share one
/// path with every other span load. A gradient on a bar is ENG-E-0013: a truss
/// has no bending.
pub(crate) fn for_member(
    id: engine_core::MemberId,
    dim: Dim,
    kind: &str,
    cases: &[Vec<input::TemperatureLoad>],
    loads: &mut [Vec<MemberLoad>],
) -> Result<Vec<Option<Change>>, EngineError> {
    let truss = matches!(kind, "truss2d.linear" | "truss3d.linear");
    let mut changes = Vec::with_capacity(cases.len());
    for (case, loads) in cases.iter().zip(loads) {
        let mut records = case.iter().filter(|record| record.member == id);
        let found = records.next();
        if records.next().is_some() {
            return Err(EngineError::new(
                "ENG-E-0002",
                format!("Temperature is repeated on member {}.", id.0),
            ));
        }
        let mut change = None;
        if let Some(record) = found {
            let [y, z] = record.gradient_kelvin_per_m;
            if (truss && y != 0.0) || ((truss || dim == Dim::D2) && z != 0.0) {
                return Err(EngineError::new(
                    "ENG-E-0013",
                    format!("Temperature gradient has no bending to act on in {kind}."),
                ));
            }
            if truss {
                change = Some(Change {
                    alpha_per_kelvin: record.alpha_per_kelvin,
                    delta_t_kelvin: record.delta_t_kelvin,
                });
            } else {
                // ε = α(ΔT + Gy y + Gz z) = ε₀ − y rz′ + z ry′.
                let alpha = record.alpha_per_kelvin;
                loads.push(MemberLoad::InitialStrain {
                    axial: alpha * record.delta_t_kelvin,
                    curvature: [alpha * z, -alpha * y],
                });
            }
        }
        changes.push(change);
    }
    Ok(changes)
}

/// Model whose nodal loads include the equivalent joint forces.
///
/// An empty temperature list returns `model`. A non-empty list returns the
/// clone from [`with_joint_forces`]. Stiffness stays on the caller's original
/// model: this function only changes the loads seen by the assembler.
pub(crate) fn model_for_system<'a>(
    model: &'a engine_model::Model,
    members: &[Member],
    temperature: &[Vec<crate::input::TemperatureLoad>],
) -> Result<Cow<'a, engine_model::Model>, EngineError> {
    if temperature.iter().any(|case| !case.is_empty()) {
        Ok(Cow::Owned(with_joint_forces(model, members)?))
    } else {
        Ok(Cow::Borrowed(model))
    }
}

/// Clones `model` and appends equivalent joint forces as nodal loads.
///
/// The original model is left unchanged. Zero components are omitted. The
/// numeric value comes from [`LinearTruss::fixed_end_uniform_temperature`].
pub(crate) fn with_joint_forces(
    model: &engine_model::Model,
    members: &[Member],
) -> Result<engine_model::Model, EngineError> {
    let mut loaded = model.clone();
    let map = DofMap::new(&model.nodes)?;
    for member in members {
        if member.temperature.iter().all(Option::is_none) {
            continue;
        }
        if member.temperature.len() != model.cases.len() {
            return Err(EngineError::new(
                "ENG-E-0012",
                "Temperature cases do not match the model.",
            ));
        }
        let bar = truss_from(member)?;
        let coords = member
            .nodes
            .iter()
            .map(|node| map.coordinates(*node))
            .collect::<Result<Vec<_>, _>>()?;
        let ctx = ElementCtx {
            dim: member.dim,
            coords: &coords,
            params: &member.params,
        };
        let dofs = member.element.dofs_per_node();
        let width = dofs.len();
        for (case_index, change) in member.temperature.iter().enumerate() {
            let Some(change) = change else { continue };
            let thermal = bar.fixed_end_uniform_temperature(
                &ctx,
                change.alpha_per_kelvin,
                change.delta_t_kelvin,
                &[],
            )?;
            if thermal.joint_forces.len() != width * member.nodes.len() {
                return Err(EngineError::new(
                    "ENG-E-0012",
                    "Temperature joint forces do not match the member.",
                ));
            }
            for (node_index, node) in member.nodes.iter().enumerate() {
                let start = node_index * width;
                let mut values = Vec::new();
                for (offset, dof) in dofs.iter().enumerate() {
                    let value = thermal.joint_forces[start + offset];
                    if value != 0.0 {
                        values.push(engine_model::DofValue { dof: *dof, value });
                    }
                }
                if !values.is_empty() {
                    loaded.cases[case_index]
                        .loads
                        .push(engine_model::NodalLoad {
                            node: *node,
                            values,
                        });
                }
            }
        }
    }
    Ok(loaded)
}

/// Heated bar for recovery of the cases that act together, by position and with the factor
/// that multiplies ΔT.
///
/// Linear static passes one with 1. A nonlinear state passes the accepted factors
/// so the reported axial matches the joint forces applied by the solver.
/// `None` keeps the assembled element.
pub(crate) fn recovery_bar(
    member: &Member,
    cases: &[(usize, f64)],
) -> Result<Option<LinearTruss>, EngineError> {
    let mut changes = Vec::new();
    for &(case, factor) in cases {
        let change = member
            .temperature
            .get(case)
            .ok_or_else(|| EngineError::new("ENG-E-0012", "Temperature case is missing."))?;
        changes.extend(change.map(|c| (c.alpha_per_kelvin, c.delta_t_kelvin * factor)));
    }
    let (expansion, change) = match changes[..] {
        [] => return Ok(None),
        [only] => only,
        // Each one may have its own expansion.
        _ => (1.0, changes.iter().map(|(a, t)| a * t).sum()),
    };
    truss_from(member)?
        .with_fixed_end_uniform_temperature(expansion, change)
        .map(Some)
}

/// Moves the initial strains of a truss from `loads` to a bar that recovers them.
/// `None` for the other elements, which take them as a span load.
pub(crate) fn strained_bar(
    member: &Member,
    loads: &mut Vec<MemberLoad>,
) -> Result<Option<LinearTruss>, EngineError> {
    if member.temperature.iter().all(Option::is_none) {
        return Ok(None);
    }
    let mut strain = 0.0;
    loads.retain(|load| match load {
        MemberLoad::InitialStrain { axial, .. } => {
            strain += axial;
            false
        }
        _ => true,
    });
    truss_from(member)?
        .with_fixed_end_uniform_temperature(1.0, strain)
        .map(Some)
}

/// One optional heated bar per member, at load factor 1.
pub(crate) fn recovery_bars(
    members: &[Member],
    case: usize,
) -> Result<Vec<Option<LinearTruss>>, EngineError> {
    members
        .iter()
        .map(|member| recovery_bar(member, &[(case, 1.0)]))
        .collect()
}

fn truss_from(member: &Member) -> Result<LinearTruss, EngineError> {
    let scalar = |name: &str| {
        member.params.scalars.get(name).copied().ok_or_else(|| {
            EngineError::new(
                "ENG-E-0012",
                format!("Missing {name} on member {}.", member.id.0),
            )
        })
    };
    LinearTruss::new(member.dim, scalar("E")?, scalar("A")?, scalar("rho")?)
}
