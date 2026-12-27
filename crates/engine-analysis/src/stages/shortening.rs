//! Shortening of columns and walls while a building grows, and how much to correct it.
use super::solve::Outcome;
use super::{invalid, Placement};
use engine_core::{Dof, EResult, NodeId, Real};

/// What a column does at one of its nodes, from the base up. Lengths in m.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColumnLevel {
    /// Top of the column at a floor.
    pub node: NodeId,
    /// Stage where it appears, by position.
    pub built: usize,
    /// How much its place had already gone down when it was built: levelling the floor takes
    /// it away. It is what the node of the level below had moved since its own floor.
    pub before: Real,
    /// How much it goes down from then to the stage asked for.
    pub after: Real,
    /// `after` less that of the reference column: the slope of the floor beams.
    pub differential: Real,
    /// How much higher to build the node so that it ends at its design level.
    pub raised: Real,
    /// How much longer to make the column below it, whose lower end is at the level that the
    /// structure has by then, raised as said here.
    pub longer: Real,
}

/// Vertical movement of columns, each one a list of nodes from the lowest up, at the end of
/// `stage`. The direction is up: +Z in space, +Y in the plane. The one at `reference` gives
/// the differential, node by node, so all of them need the same number of levels.
///
/// Nodes start at their design level, so the stages that build them need
/// [`Placement::Design`].
///
/// # Errors
/// ENG-E-0010 if a column has no nodes or another number of them, a node does not exist in the
/// stage, or it was placed on the deformed structure.
pub fn shortening(
    outcome: &Outcome<'_>,
    columns: &[Vec<NodeId>],
    reference: usize,
    stage: usize,
) -> EResult<Vec<Vec<ColumnLevel>>> {
    let levels = columns.get(reference).map(Vec::len);
    if levels.is_none_or(|n| n == 0) || columns.iter().any(|c| Some(c.len()) != levels) {
        return Err(invalid(
            "every column needs the same number of levels, at least one, and the reference must be one of them.",
        ));
    }
    if stage >= outcome.stages.len() {
        return Err(invalid("the stage of the shortening does not exist."));
    }
    let map = &outcome.constant.map;
    let model = outcome.job.model;
    let mut found = Vec::with_capacity(columns.len());
    for column in columns {
        let mut rows: Vec<ColumnLevel> = Vec::with_capacity(column.len());
        for (i, &node) in column.iter().enumerate() {
            let dim = model.nodes.iter().find(|n| n.id == node).map(|n| n.dim);
            let up = match dim {
                Some(engine_core::Dim::D2) => Dof::Uy,
                _ => Dof::Uz,
            };
            let index = map.global_index(node, up)?.0 as usize;
            let holds = |s: &super::StageState| {
                let mut parts = s.total.parts.iter().zip(outcome.job.parts);
                let mut links = s.links.iter().zip(&outcome.constant.links);
                parts.any(|(state, part)| state.is_some() && part.nodes.contains(&node))
                    || links.any(|(force, link)| force.is_some() && link.joins(node))
            };
            let built = outcome.stages[..=stage].iter().position(holds);
            let built = built
                .filter(|_| holds(&outcome.stages[stage]))
                .ok_or_else(|| {
                    invalid(format!(
                        "node {} of a column does not exist in the stage asked for.",
                        node.0
                    ))
                })?;
            if outcome.job.stages[built].placement != Placement::Design {
                return Err(invalid(format!(
                    "node {} of a column was placed on the deformed structure: use the design position.",
                    node.0
                )));
            }
            let down = |s: usize| -outcome.stages[s].total.u[index];
            let after = down(stage);
            let (mut before, mut lower) = (0.0, 0.0);
            if let Some(below) = i.checked_sub(1).map(|i| (column[i], rows[i])) {
                let (node, row) = below;
                let index = map.global_index(node, up)?.0 as usize;
                before = -outcome.stages[built].arrived[index];
                lower = row.raised;
            }
            rows.push(ColumnLevel {
                node,
                built,
                before,
                after,
                differential: 0.0,
                raised: after,
                longer: after - lower + before,
            });
        }
        found.push(rows);
    }
    let base: Vec<_> = found[reference].iter().map(|r| r.after).collect();
    for row in &mut found {
        for (level, base) in row.iter_mut().zip(&base) {
            level.differential = level.after - base;
        }
    }
    Ok(found)
}
