//! Members divided inside: which ones, their joints, and the model that has them.
//!
//! The joints exist only in the system of equations. The input, the results, stories, and
//! groups keep the nodes and members of the user; [`super::advanced`] takes the joints out
//! of the nodes it reports. The mechanics are in `engine_elements_frame::DividedMember`.
use super::*;
use engine_elements_frame::DividedMember;
use engine_model::{Model, Node};
use std::borrow::Cow;

/// Most joints that a run adds to its system, to bound its memory.
const MAX_JOINTS: usize = 120_000;

/// Whether a kind bends and has a geometric stiffness that improves with more parts.
/// A bar in parts is a mechanism, and a fiber member already integrates its length.
fn divides(kind: &str) -> bool {
    kind.starts_with("frame") && !crate::fibers::is(kind)
}

/// Gives numbers to the joints, after every node of the user.
pub(super) struct Divider {
    parts: usize,
    next: u32,
    added: usize,
}

impl Divider {
    pub fn new(model: &Model, parts: usize) -> Self {
        Self {
            parts,
            next: model.nodes.iter().map(|n| n.id.0).max().unwrap_or(0),
            added: 0,
        }
    }

    /// The member between `ends`, with its joints. `make(first, last)` builds one that
    /// carries what the member has at its first and at its last end.
    pub fn build(
        &mut self,
        kind: &str,
        (dim, ends): (Dim, &[[f64; 3]]),
        make: impl Fn(bool, bool) -> Result<Box<dyn Element>, EngineError>,
    ) -> Result<(Box<dyn Element>, Vec<Node>), EngineError> {
        let whole = make(true, true)?;
        if self.parts == 1 || !divides(kind) {
            return Ok((whole, vec![]));
        }
        let ctx = ElementCtx {
            dim,
            coords: ends,
            params: &ElementParams::default(),
        };
        let [a, b] = whole.span(&ctx)?[..] else {
            return Err(EngineError::new("ENG-E-0012", "Frame requires two ends."));
        };
        let mut joints = Vec::with_capacity(self.parts - 1);
        for coordinates in DividedMember::joint_coordinates([a, b], self.parts) {
            self.added += 1;
            self.next = self
                .next
                .checked_add(1)
                .filter(|_| self.added <= MAX_JOINTS)
                .ok_or_else(|| {
                    EngineError::new(
                        "ENG-E-0010",
                        format!("member_parts adds more than {MAX_JOINTS} joints, or node ids beyond u32: use fewer parts."),
                    )
                })?;
            joints.push(Node {
                id: engine_core::NodeId(self.next),
                dim,
                coordinates,
                dofs: dim.dofs().to_vec(),
            });
        }
        let parts = (0..self.parts)
            .map(|k| make(k == 0, k + 1 == self.parts))
            .collect::<Result<_, _>>()?;
        Ok((Box::new(DividedMember::new(whole, parts)?), joints))
    }
}

/// The model with the joints of its members, for the system of equations.
pub(super) fn with_joints<'a>(model: &'a Model, members: &[Member]) -> Cow<'a, Model> {
    if members.iter().all(|m| m.joints.is_empty()) {
        return Cow::Borrowed(model);
    }
    let mut model = model.clone();
    model
        .nodes
        .extend(members.iter().flat_map(|m| m.joints.iter().cloned()));
    Cow::Owned(model)
}

/// What `validate` and `run` reject.
pub(super) fn check(parts: usize) -> Result<(), Failure> {
    if engine_elements_frame::MEMBER_PARTS.contains(&parts) {
        return Ok(());
    }
    Err(ApiError::InvalidInput("member_parts requires 1, 2, 4, or 8".into()).into())
}

/// Movement of the joints of each divided member in a buckling shape: a column can buckle
/// between two nodes that do not move.
pub(super) fn shapes(
    members: &[Member],
    system: &LinearSystem<Backend>,
    global: &[f64],
) -> Result<Vec<Value>, Failure> {
    let map = system.dof_map();
    let mut out = Vec::new();
    for m in members.iter().filter(|m| !m.joints.is_empty()) {
        let mut points = Vec::with_capacity(m.joints.len());
        let rates = twist_rates(m, map, global)?;
        for (joint, position) in m.joints.iter().zip(m.element.joints()) {
            let mut displacements = [0.0; 6];
            for &dof in m.element.dofs_per_node() {
                displacements[dof.index()] = global[map.global_index(joint.id, dof)?.0 as usize];
            }
            let mut point = json!({"position": position, "displacements": displacements});
            if let Some(rate) = rates.get(points.len() + 1) {
                point["twist_rate"] = json!(rate);
            }
            points.push(point);
        }
        let mut shape = json!({"id": m.id.0, "points": points});
        if let [first, .., last] = rates[..] {
            shape["end_twist_rates"] = json!([first, last]);
        }
        out.push(shape);
    }
    Ok(out)
}

/// Turn about the axis per metre of a member that warps, at its first node, its joints, and its
/// last node; empty for the others. It is the only thing that the parts of a frame share.
fn twist_rates(m: &Member, map: &DofMap, global: &[f64]) -> Result<Vec<f64>, EngineError> {
    let mut coords = Vec::with_capacity(m.nodes.len());
    let mut moved = Vec::new();
    for &node in &m.nodes {
        coords.push(map.coordinates(node)?);
        for &dof in m.element.dofs_per_node() {
            moved.push(global[map.global_index(node, dof)?.0 as usize]);
        }
    }
    let ctx = ElementCtx {
        dim: m.dim,
        coords: &coords,
        params: &m.params,
    };
    m.element.shared_values(&ctx, &moved)
}

/// Says which member has a joint that a failure names, as the user does not know it.
pub(super) fn name_joints(mut failure: Failure, members: &[Member]) -> Failure {
    for found in &mut failure.1 {
        for entity in &mut found.entities {
            let owner = members.iter().find(|m| {
                let mut joints = m.joints.iter();
                joints.any(|joint| *entity == json!({"kind": "node", "id": joint.id.0}))
            });
            if let Some(owner) = owner {
                let joint = &entity["id"];
                found.cause += &format!(" Node {joint} is inside member {}.", owner.id.0);
                *entity = json!({"kind": "member", "id": owner.id.0});
            }
        }
    }
    failure
}
